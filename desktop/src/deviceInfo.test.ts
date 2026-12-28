import { describe, expect, it } from 'vitest';
import { formatDesktopLogHeading, formatDeviceLabel } from './deviceInfo';

describe('desktop deviceInfo log heading formatting', () => {
  it('distinguishes Windows 11 and Windows 10 from kernel build numbers', () => {
    expect(formatDeviceLabel({ platform: 'win32', release: '10.0.26300' })).toBe('Windows-11 (26300)');
    expect(formatDeviceLabel({ platform: 'win32', release: '10.0.22000' })).toBe('Windows-11 (22000)');
    expect(formatDeviceLabel({ platform: 'win32', release: '10.0.19045' })).toBe('Windows-10 (19045)');
  });

  it('uses macOS system version when available and falls back to release', () => {
    expect(formatDeviceLabel({ platform: 'darwin', release: '24.3.0', macSystemVersion: '15.3.1' })).toBe('macOS-15.3.1');
    expect(formatDeviceLabel({ platform: 'darwin', release: '23.6.0' })).toBe('macOS-23.6.0');
  });

  it('formats Linux distro, codename/nickname, and version from /etc/os-release', () => {
    expect(
      formatDeviceLabel({
        platform: 'linux',
        release: '6.8.0-45-generic',
        linuxOsRelease: 'NAME="Ubuntu"\nID=ubuntu\nVERSION_ID="24.04"\nVERSION_CODENAME=noble\n',
      }),
    ).toBe('Linux-ubuntu-noble-24.04');

    expect(
      formatDeviceLabel({
        platform: 'linux',
        release: '6.11.5',
        linuxOsRelease: 'NAME="Fedora Linux"\nID=fedora\nVERSION_ID=41\n',
      }),
    ).toBe('Linux-fedora-41');

    expect(
      formatDeviceLabel({
        platform: 'linux',
        release: '6.8.0',
        linuxOsRelease: null,
      }),
    ).toBe('Linux-6.8.0');
  });

  it('formats the full [BITCHORD DESKTOP ...] log heading', () => {
    expect(
      formatDesktopLogHeading('1.11.0', { platform: 'win32', release: '10.0.26300', arch: 'x64' }),
    ).toBe('[BITCHORD DESKTOP Windows-11 (26300) | v1.11.0 | x64]');
  });
});
