import dgram from 'node:dgram';
import { describe, expect, it } from 'vitest';
import { browse, encodeQuery, ipv4Interfaces, parseResponse } from './discovery';

/** Builds the answer an Android phone's mDNS responder gives to our one-shot query. */
function name(n: string): Buffer {
  return Buffer.concat([...n.split('.').map((p) => Buffer.concat([Buffer.from([Buffer.byteLength(p)]), Buffer.from(p)])), Buffer.from([0])]);
}

function record(owner: string, type: number, data: Buffer): Buffer {
  const head = Buffer.alloc(10);
  head.writeUInt16BE(type, 0);
  head.writeUInt16BE(0x8001, 2);
  head.writeUInt32BE(120, 4);
  head.writeUInt16BE(data.length, 8);
  return Buffer.concat([name(owner), head, data]);
}

function response(): Buffer {
  const header = Buffer.alloc(12);
  header.writeUInt16BE(0x8400, 2);
  header.writeUInt16BE(1, 6); // one answer
  header.writeUInt16BE(3, 10); // three additional
  const instance = 'Pixel 9 Pro._bitchord._tcp.local';
  const srv = Buffer.concat([Buffer.from([0, 0, 0, 0, 0xb8, 0x9f]), name('Android-3.local')]);
  const txt = Buffer.concat(['id=abc123', 'v=1'].map((e) => Buffer.concat([Buffer.from([e.length]), Buffer.from(e)])));
  return Buffer.concat([
    header,
    record('_bitchord._tcp.local', 12, name(instance)),
    record(instance, 33, srv),
    record(instance, 16, txt),
    record('Android-3.local', 1, Buffer.from([192, 168, 43, 1])),
  ]);
}


const portBytes = (port: number) => Buffer.from([(port >> 8) & 0xff, port & 0xff]);
const txt = (...entries: string[]) =>
  Buffer.concat(entries.map((entry) => Buffer.concat([Buffer.from([entry.length]), Buffer.from(entry)])));

/**
 * A real-shaped DNS-SD response to our PTR query, as an Android responder
 * sends it: the question echoed back, compressed names everywhere, cache-flush
 * bits on the unique records, AAAA/NSEC beside the A, and the additional
 * records out of their natural order. [addresses] are the A records the host
 * advertises, in packet order.
 */
function compressedResponse({ addresses = [[192, 168, 0, 100]] as number[][] } = {}): Buffer {
  const header = Buffer.alloc(12);
  header.writeUInt16BE(0x8400, 2); // response, authoritative
  header.writeUInt16BE(1, 4); // one echoed question
  header.writeUInt16BE(1, 6); // one answer (PTR)
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(addresses.length + 4, 10); // A records, AAAA, NSEC, SRV, TXT

  const labels = (parts: string[]) =>
    Buffer.concat(
      parts.map((part) => {
        const bytes = Buffer.from(part);
        return Buffer.concat([Buffer.from([bytes.length]), bytes]);
      }),
    );
  const pointer = (offset: number) => Buffer.from([0xc0 | (offset >> 8), offset & 0xff]);
  const rr = (owner: Buffer, type: number, cls: number, data: Buffer) => {
    const head = Buffer.alloc(10);
    head.writeUInt16BE(type, 0);
    head.writeUInt16BE(cls, 2);
    head.writeUInt32BE(120, 4);
    head.writeUInt16BE(data.length, 8);
    return Buffer.concat([owner, head, data]);
  };

  const question = Buffer.concat([labels(['_bitchord', '_tcp', 'local']), Buffer.from([0])]);
  const serviceAt = 12;
  const localAt = serviceAt + 1 + '_bitchord'.length + 1 + '_tcp'.length;
  const instance = Buffer.concat([labels(['Nothing Phone (4a)']), pointer(serviceAt)]);
  const host = Buffer.concat([labels(['Android_BJ406E4X']), pointer(localAt)]);

  const head = Buffer.concat([header, question, Buffer.from([0, 12, 0x80, 0x01])]);
  const ptr = rr(pointer(serviceAt), 12, 0x0001, instance);
  const instanceAt = head.length + 2 + 10;

  return Buffer.concat([
    head,
    ptr,
    // Every A first, before the SRV that names the host.
    ...addresses.map((a) => rr(host, 1, 0x8001, Buffer.from(a))),
    rr(host, 28, 0x8001, Buffer.alloc(16, 0)),
    rr(host, 47, 0x8001, Buffer.concat([host, Buffer.from([0x00, 0x06, 0x40])])),
    rr(pointer(instanceAt), 33, 0x8001, Buffer.concat([Buffer.from([0, 0, 0, 0]), portBytes(47231), host])),
    rr(pointer(instanceAt), 16, 0x8001, txt('v=1', 'id=abc123', 'platform=android')),
  ]);
}

const instance = 'Nothing Phone (4a)._bitchord._tcp.local';

/** Just the PTR half of the announcement. */
function ptrPacket(): Buffer {
  const header = Buffer.alloc(12);
  header.writeUInt16BE(0x8400, 2);
  header.writeUInt16BE(1, 4);
  header.writeUInt16BE(1, 6);
  return Buffer.concat([
    header,
    name('_bitchord._tcp.local'),
    Buffer.from([0, 12, 0x80, 0x01]),
    record('_bitchord._tcp.local', 12, name(instance)),
  ]);
}

/** The instance's own SRV/TXT/A records, in a datagram of their own. */
function instancePacket(): Buffer {
  const header = Buffer.alloc(12);
  header.writeUInt16BE(0x8400, 2);
  header.writeUInt16BE(3, 10);
  return Buffer.concat([
    header,
    record(instance, 33, Buffer.concat([Buffer.from([0, 0, 0, 0]), portBytes(47231), name('Android_BJ406E4X.local')])),
    record(instance, 16, txt('v=1', 'id=abc123', 'platform=android')),
    record('Android_BJ406E4X.local', 1, Buffer.from([192, 168, 0, 100])),
  ]);
}

describe('mDNS', () => {
  it('asks for the service by unicast', () => {
    const q = encodeQuery('_bitchord._tcp.local');
    expect(q.readUInt16BE(4)).toBe(1);
    expect(q.readUInt16BE(q.length - 2)).toBe(0x8001);
  });

  it('reads a phone out of its answer', () => {
    expect(parseResponse(response(), '10.0.0.9')).toEqual([
      { id: 'abc123', name: 'Pixel 9 Pro', host: '192.168.43.1', port: 0xb89f, via: 'mdns' },
    ]);
  });

  it('reads a compressed DNS-SD response with AAAA and NSEC beside the A', () => {
    expect(parseResponse(compressedResponse(), '192.168.0.100')).toEqual([
      { id: 'abc123', name: 'Nothing Phone (4a)', host: '192.168.0.100', port: 47231, via: 'mdns' },
    ]);
  });

  it('prefers the address on the announcement’s own network over a stale first A', () => {
    const [phone] = parseResponse(
      compressedResponse({ addresses: [[10, 8, 0, 4], [192, 168, 0, 100]] }),
      '192.168.0.100',
    );
    expect(phone?.host).toBe('192.168.0.100');
  });

  it('assembles the device when the PTR and its instance records arrive in separate packets', () => {
    const from = '192.168.0.100';
    const combined = [...parseResponse(ptrPacket(), from), ...parseResponse(instancePacket(), from)];
    expect(combined).toContainEqual({
      id: 'abc123',
      name: 'Nothing Phone (4a)',
      host: '192.168.0.100',
      port: 47231,
      via: 'mdns',
    });
  });

  it('ignores queries and junk', () => {
    expect(parseResponse(encodeQuery('_bitchord._tcp.local'), '1.2.3.4')).toEqual([]);
    expect(parseResponse(Buffer.from([1, 2, 3]), '1.2.3.4')).toEqual([]);
  });

  /**
   * The failure a host firewall leaves: the phone's answer to the ephemeral
   * unicast query is dropped before the socket (UFW's default rules do that),
   * while mDNS multicast is let through. A responder on the real stack that
   * answers only a query from the mDNS port, by multicast, is exactly that.
   */
  it('hears a phone that answers the group when the unicast reply is blocked', async (ctx) => {
    const responder = dgram.createSocket({ type: 'udp4', reuseAddr: true });
    responder.on('error', () => {});
    const closed = new Promise<void>((resolve) => responder.once('close', () => resolve()));
    let joined = 0;
    const bound = await new Promise<boolean>((resolve) => {
      responder.bind(5353, () => {
        for (const address of ipv4Interfaces()) {
          try {
            responder.addMembership('224.0.0.251', address);
            joined += 1;
          } catch {
            /* this interface can't do multicast */
          }
        }
        resolve(true);
      });
      responder.once('error', () => resolve(false));
    });
    if (!bound || !joined) {
      responder.close();
      await closed;
      return ctx.skip();
    }
    responder.on('message', (packet, rinfo) => {
      // Only the query that came from the mDNS port, and only the query
      // itself: our own multicast answer comes back to us as well.
      if (rinfo.port !== 5353 || packet.length < 12 || (packet.readUInt16BE(2) & 0x8000) !== 0) return;
      responder.send(compressedResponse(), 5353, '224.0.0.251');
    });
    try {
      const found = await browse(1500);
      expect(found).toContainEqual({
        id: 'abc123',
        name: 'Nothing Phone (4a)',
        host: '192.168.0.100',
        port: 47231,
        via: 'mdns',
      });
    } finally {
      responder.close();
      await closed;
    }
  }, 10_000);
});
