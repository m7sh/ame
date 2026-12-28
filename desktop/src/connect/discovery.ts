import { execFile } from 'node:child_process';
import dgram from 'node:dgram';
import os from 'node:os';
import { CONNECT_SERVICE } from '@bitchord/shared/connect';

/**
 * Finding phones running BitChord on this computer's networks.
 *
 * **mDNS, two ways.** A query for `_bitchord._tcp.local` goes out from an
 * ephemeral port on every IPv4 interface. RFC 6762 §6.7 has a responder answer
 * such a query by unicast, straight back to that port. That matters on
 * Windows twice over: its own mDNS service already holds port 5353, and its
 * firewall drops unsolicited inbound UDP on a "Public" network, which a phone
 * hotspot or a USB tether usually is. A reply to a packet this computer just
 * sent is not unsolicited.
 *
 * On Linux the opposite happens: the host firewall often accepts the standard
 * mDNS multicast on 5353 but drops the unicast reply to the ephemeral port
 * (see [askMulticast]). So the same search also runs the ordinary way, from
 * port 5353 on the group, and takes whatever either path hears.
 *
 * **The gateway.** On a phone's hotspot or USB tether the phone *is* the
 * default gateway, and mDNS over those links is the least dependable of all,
 * so the gateway is always a candidate to dial as well.
 *
 * Nothing here trusts what it finds: a candidate is only an address to dial,
 * and who answers is settled by the handshake's keys.
 */

export interface Found {
  /** The phone's Connect id (its TXT `id`); null from a gateway guess until it says hello. */
  id: string | null;
  name: string | null;
  host: string;
  port: number;
  via: 'mdns' | 'gateway' | 'remembered';
}

const MDNS_GROUP = '224.0.0.251';
const MDNS_PORT = 5353;
const SERVICE = `${CONNECT_SERVICE}.local`;

type Collect = (packet: Buffer, source: string) => void;

/** Asks every interface at once; what answers within [waitMs]. [port] is the mDNS port, for tests. */
export async function browse(waitMs = 1500, port = MDNS_PORT): Promise<Found[]> {
  const found = new Map<string, Found>();
  const collect: Collect = (packet, source) => {
    for (const entry of parseResponse(packet, source)) {
      const key = entry.id ?? `${entry.host}:${entry.port}`;
      if (!found.has(key)) found.set(key, entry);
    }
  };
  const unicast = encodeQuery(SERVICE);
  const multicast = encodeQuery(SERVICE, false);
  const sockets = ipv4Interfaces().map((address) => askUnicast(address, port, unicast, waitMs, collect));
  await Promise.all([...sockets, askMulticast(port, multicast, waitMs, collect)]);
  return [...found.values()];
}

/** The ephemeral-port query a responder answers by unicast (RFC 6762 §6.7). */
function askUnicast(address: string, port: number, query: Buffer, waitMs: number, collect: Collect): Promise<void> {
  return new Promise((resolve) => {
    const socket = dgram.createSocket({ type: 'udp4', reuseAddr: true });
    const done = () => {
      try {
        socket.close();
      } catch {
        /* closed already */
      }
      resolve();
    };
    socket.on('error', (error) => {
      console.warn(`BitChord: Connect mDNS on ${address} failed:`, error);
      done();
    });
    socket.on('message', (packet, rinfo) => collect(packet, rinfo.address));
    socket.bind(0, address, () => {
      try {
        socket.setMulticastInterface(address);
        socket.setMulticastTTL(255);
        socket.send(query, port, MDNS_GROUP);
        // Twice: the first packet on a link that just came up is often lost.
        setTimeout(() => socket.send(query, port, MDNS_GROUP), 300);
      } catch {
        return done();
      }
      setTimeout(done, waitMs);
    });
  });
}

let multicastFailure = '';

/**
 * The standard mDNS port, joined on every interface and asked by multicast.
 * A host firewall commonly lets mDNS multicast through while dropping the
 * unicast answer to an ephemeral port: UFW's default rules accept only
 * `224.0.0.251:5353` inbound, and the kernel then logs the phone's reply
 * (`SRC=phone DST=this-pc SPT=5353 DPT=<ephemeral> PROTO=UDP`) as blocked -
 * visible in tcpdump, never delivered to the socket the query came from.
 * Asking from this port, without the QU bit, has the phone answer the group
 * instead, which those rules do accept.
 *
 * Windows keeps 5353 for its own responder, so failing to bind there is
 * expected and must not disturb the ephemeral sockets.
 */
function askMulticast(port: number, query: Buffer, waitMs: number, collect: Collect): Promise<void> {
  return new Promise((resolve) => {
    const socket = dgram.createSocket({ type: 'udp4', reuseAddr: true });
    let settled = false;
    let bound = false;
    const done = () => {
      if (settled) return;
      settled = true;
      try {
        socket.close();
      } catch {
        /* closed already */
      }
      resolve();
    };
    socket.on('error', (error) => {
      // Only failing to bind the port ends this listener; once bound, a send that fails on one
      // interface is reported to its own callback and the others keep listening.
      if (bound) return;
      // Once per process, not once per scan: a machine without the port logs once.
      if (!multicastFailure) {
        multicastFailure = String(error);
        console.warn(`BitChord: Connect mDNS multicast on ${port} unavailable:`, error);
      }
      done();
    });
    socket.on('message', (packet, rinfo) => collect(packet, rinfo.address));
    socket.bind(port, () => {
      bound = true;
      const addresses = ipv4Interfaces();
      let joined = 0;
      for (const address of addresses) {
        try {
          socket.addMembership(MDNS_GROUP, address);
          joined += 1;
        } catch {
          /* an interface without multicast is one less way to hear the phone */
        }
      }
      if (!joined) return done();
      const send = () => {
        for (const address of addresses) {
          try {
            socket.setMulticastInterface(address);
            // A failed send arrives here, not as a socket 'error': that interface is skipped.
            socket.send(query, port, MDNS_GROUP, () => {});
          } catch {
            /* that interface's send failed; the others and the unicast queries remain */
          }
        }
      };
      try {
        socket.setMulticastTTL(255);
        send();
        setTimeout(send, 300);
      } catch {
        return done();
      }
      setTimeout(done, waitMs);
    });
  });
}

/** This computer's IPv4 addresses, the loopback and link-local ones left out. */
export function ipv4Interfaces(): string[] {
  return Object.values(os.networkInterfaces())
    .flat()
    .filter((i): i is os.NetworkInterfaceInfo => !!i && i.family === 'IPv4' && !i.internal && !i.address.startsWith('169.254.'))
    .map((i) => i.address);
}

/** A short fingerprint of the networks this computer is on, to notice when it moves. */
export const networkSignature = () => ipv4Interfaces().sort().join(',');

/**
 * The default gateways, read off the routing table — the phone, on a hotspot
 * or tether. Falls back to each subnet's `.1`, which is where Android puts
 * itself on most of them.
 */
export async function gateways(): Promise<string[]> {
  const read = await routeTable().catch(() => '');
  const out = new Set<string>();
  for (const match of read.matchAll(/\b(\d{1,3}(?:\.\d{1,3}){3})\b/g)) {
    const ip = match[1]!;
    if (isGatewayCandidate(ip, read)) out.add(ip);
  }
  for (const address of ipv4Interfaces()) {
    const parts = address.split('.');
    out.add(`${parts[0]}.${parts[1]}.${parts[2]}.1`);
  }
  // Not this computer itself.
  for (const own of ipv4Interfaces()) out.delete(own);
  return [...out].filter((ip) => !ip.startsWith('0.') && !ip.startsWith('255.') && !ip.startsWith('127.'));
}

function routeTable(): Promise<string> {
  const [cmd, args]: [string, string[]] =
    process.platform === 'win32'
      ? ['route', ['print', '-4', '0.0.0.0']]
      : process.platform === 'darwin'
        ? ['netstat', ['-rn', '-f', 'inet']]
        : ['ip', ['-4', 'route', 'show', 'default']];
  return new Promise((resolve, reject) =>
    execFile(cmd, args, { timeout: 3000, windowsHide: true }, (error, stdout) => (error ? reject(error) : resolve(stdout))),
  );
}

/** Only the gateway column of default-route lines, as each platform prints them. */
function isGatewayCandidate(ip: string, table: string): boolean {
  for (const line of table.split(/\r?\n/)) {
    if (!line.includes(ip)) continue;
    const cols = line.trim().split(/\s+/);
    if (process.platform === 'win32' && cols[0] === '0.0.0.0' && cols[1] === '0.0.0.0' && cols[2] === ip) return true;
    if (process.platform === 'darwin' && cols[0] === 'default' && cols[1] === ip) return true;
    if (process.platform === 'linux' && cols[0] === 'default' && cols[1] === 'via' && cols[2] === ip) return true;
  }
  return false;
}

// ---- DNS, the little of it mDNS needs -----------------------------------------------------

const TYPE_A = 1;
const TYPE_PTR = 12;
const TYPE_TXT = 16;
const TYPE_SRV = 33;
/** The QU bit: "answer me by unicast". */
const UNICAST_RESPONSE = 0x8000;

function encodeName(name: string): Buffer {
  const parts = name.split('.').filter(Boolean);
  return Buffer.concat([...parts.map((p) => Buffer.concat([Buffer.from([Buffer.byteLength(p)]), Buffer.from(p)])), Buffer.from([0])]);
}

export function encodeQuery(name: string, unicast = true): Buffer {
  const header = Buffer.alloc(12);
  header.writeUInt16BE(1, 4); // one question
  const tail = Buffer.alloc(4);
  tail.writeUInt16BE(TYPE_PTR, 0);
  tail.writeUInt16BE((unicast ? UNICAST_RESPONSE : 0) | 1, 2);
  return Buffer.concat([header, encodeName(name), tail]);
}

function readName(packet: Buffer, offset: number, depth = 0): [string, number] {
  const labels: string[] = [];
  let at = offset;
  let end = -1;
  while (at < packet.length) {
    const len = packet[at]!;
    if (len === 0) {
      at += 1;
      break;
    }
    if ((len & 0xc0) === 0xc0) {
      if (depth > 10 || at + 1 >= packet.length) throw new Error('bad name');
      const pointer = ((len & 0x3f) << 8) | packet[at + 1]!;
      if (end < 0) end = at + 2;
      const [rest] = readName(packet, pointer, depth + 1);
      if (rest) labels.push(rest);
      at = -1;
      break;
    }
    labels.push(packet.toString('utf8', at + 1, at + 1 + len));
    at += 1 + len;
  }
  return [labels.join('.'), end >= 0 ? end : at];
}

interface DnsRecord {
  name: string;
  type: number;
  data: Buffer;
  dataAt: number;
}

/**
 * The best of a host's IPv4 addresses: the one sharing the longest prefix
 * with [from], the address the announcement actually came from. A phone can
 * advertise several (Wi-Fi, a VPN, a stale lease); the first is not
 * necessarily the one this computer can reach.
 */
export function closestAddress(addresses: string[], from: string): string | null {
  const usable = addresses
    .map((address) => address.trim())
    .filter((address) => /^\d{1,3}(\.\d{1,3}){3}$/.test(address))
    .filter((address) => !address.startsWith('0.') && !address.startsWith('127.') && !address.startsWith('169.254.') && address !== '255.255.255.255');
  if (!usable.length) return null;
  const bits = (address: string): number =>
    address.split('.').reduce((value, octet) => ((value << 8) | (Number(octet) & 0xff)) >>> 0, 0) >>> 0;
  const source = bits(from);
  let best = usable[0]!;
  let bestScore = -1;
  for (const address of usable) {
    const diff = (bits(address) ^ source) >>> 0;
    const score = diff === 0 ? 32 : Math.clz32(diff);
    if (score > bestScore) {
      best = address;
      bestScore = score;
    }
  }
  return best;
}

const addressOf = (data: Buffer): string | null => (data.length === 4 ? [...data].join('.') : null);

/** Every PTR/SRV/TXT/A record in a response, then the services they add up to. */
export function parseResponse(packet: Buffer, from: string): Found[] {
  try {
    if (packet.length < 12 || (packet.readUInt16BE(2) & 0x8000) === 0) return [];
    const counts = [4, 6, 8, 10].map((o) => packet.readUInt16BE(o));
    let at = 12;
    for (let q = 0; q < counts[0]!; q++) at = readName(packet, at)[1] + 4;
    const records: DnsRecord[] = [];
    const total = counts[1]! + counts[2]! + counts[3]!;
    for (let r = 0; r < total && at < packet.length; r++) {
      const [name, next] = readName(packet, at);
      const type = packet.readUInt16BE(next);
      const len = packet.readUInt16BE(next + 8);
      const dataAt = next + 10;
      records.push({ name, type, data: packet.subarray(dataAt, dataAt + len), dataAt });
      at = dataAt + len;
    }

    const service = SERVICE.toLowerCase();
    const instances: string[] = [];
    const seen = new Set<string>();
    const addInstance = (name: string) => {
      const key = name.toLowerCase();
      if (!key || seen.has(key)) return;
      seen.add(key);
      instances.push(name);
    };
    for (const record of records) {
      if (record.type === TYPE_PTR && record.name.toLowerCase() === service) addInstance(readName(packet, record.dataAt)[0]);
    }
    // The PTR and the instance's own records are not guaranteed to share a
    // datagram (a large answer is split, and records refresh on their own
    // TTLs). An SRV owner under the service names the same instance, so it can
    // stand in for a PTR that arrived in another packet or was suppressed.
    for (const record of records) {
      if (record.type === TYPE_SRV && record.name.toLowerCase().endsWith(`.${service}`)) addInstance(record.name);
    }

    return instances.flatMap((instance) => {
      const key = instance.toLowerCase();
      const srv = records.find((r) => r.type === TYPE_SRV && r.name.toLowerCase() === key);
      if (!srv) return [];
      const port = srv.data.readUInt16BE(4);
      const target = readName(packet, srv.dataAt + 6)[0];
      const addresses = records
        .filter((r) => r.type === TYPE_A && r.name.toLowerCase() === target.toLowerCase())
        .map((r) => addressOf(r.data))
        .filter((a): a is string => !!a);
      const host = closestAddress(addresses, from) ?? from;
      const txt = records.find((r) => r.type === TYPE_TXT && r.name.toLowerCase() === key);
      const attrs = txt ? parseTxt(txt.data) : {};
      return [
        {
          id: attrs.id ?? null,
          name: instance.slice(0, instance.length - SERVICE.length - 1),
          host,
          port,
          via: 'mdns' as const,
        },
      ];
    });
  } catch (error) {
    // A malformed datagram must not take discovery down, but it must not be
    // invisible either: a packet that never parses looks exactly like a phone
    // that never answered.
    console.warn('BitChord: Connect mDNS response could not be parsed:', error);
    return [];
  }
}

function parseTxt(data: Buffer): Record<string, string> {
  const out: Record<string, string> = {};
  let at = 0;
  while (at < data.length) {
    const len = data[at]!;
    const entry = data.toString('utf8', at + 1, at + 1 + len);
    const eq = entry.indexOf('=');
    if (eq > 0) out[entry.slice(0, eq).toLowerCase()] = entry.slice(eq + 1);
    at += 1 + len;
  }
  return out;
}
