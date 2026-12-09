import { beforeEach, describe, expect, it, vi } from 'vitest';

const native = vi.hoisted(() => ({
  active: true,
  invoke: vi.fn<(command: string) => Promise<string>>(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => native.active,
  invoke: native.invoke,
}));

const loadHelper = async () => (await import('./native-capabilities')).isNativeFeatureSupported;

beforeEach(() => {
  vi.resetModules();
  native.active = true;
  native.invoke.mockReset();
});

describe('isNativeFeatureSupported', () => {
  it('accepts a native version equal to the requested minimum', async () => {
    native.invoke.mockResolvedValueOnce('0.9.0');
    const isNativeFeatureSupported = await loadHelper();

    expect(await isNativeFeatureSupported('0.9.0')).toBe(true);
  });

  it('rejects a native version below the requested minimum', async () => {
    native.invoke.mockResolvedValueOnce('0.8.5');
    const isNativeFeatureSupported = await loadHelper();

    expect(await isNativeFeatureSupported('0.9.0')).toBe(false);
  });

  it('falls back to app_version for compatible old shells', async () => {
    native.invoke
      .mockRejectedValueOnce('Command get_native_version not found')
      .mockResolvedValueOnce('0.8.5');
    const isNativeFeatureSupported = await loadHelper();

    expect(await isNativeFeatureSupported('0.8.5')).toBe(true);
  });

  it('propagates a genuine get_native_version IPC failure', async () => {
    const failure = 'Command get_native_version not allowed by ACL';
    native.invoke.mockRejectedValueOnce(failure);
    const isNativeFeatureSupported = await loadHelper();

    await expect(isNativeFeatureSupported('0.8.5')).rejects.toBe(failure);
    expect(native.invoke).toHaveBeenCalledOnce();
  });

  it('propagates a genuine app_version IPC failure after fallback', async () => {
    const failure = new Error('app_version serialization failed');
    native.invoke
      .mockRejectedValueOnce('Command get_native_version not found')
      .mockRejectedValueOnce(failure);
    const isNativeFeatureSupported = await loadHelper();

    await expect(isNativeFeatureSupported('0.8.5')).rejects.toBe(failure);
  });

  it('rejects an invalid requested semver before checking the environment', async () => {
    native.active = false;
    const isNativeFeatureSupported = await loadHelper();

    await expect(isNativeFeatureSupported('next')).rejects.toThrow(/semver/i);
    expect(native.invoke).not.toHaveBeenCalled();
  });

  it('resolves false outside Tauri', async () => {
    native.active = false;
    const isNativeFeatureSupported = await loadHelper();

    expect(await isNativeFeatureSupported('0.8.0')).toBe(false);
    expect(native.invoke).not.toHaveBeenCalled();
  });

  it('resolves false when both version commands are missing', async () => {
    native.invoke
      .mockRejectedValueOnce('Command get_native_version not found')
      .mockRejectedValueOnce('Command app_version not found');
    const isNativeFeatureSupported = await loadHelper();

    expect(await isNativeFeatureSupported('0.8.0')).toBe(false);
  });

  it('memoizes the native version lookup across repeated calls', async () => {
    native.invoke.mockResolvedValueOnce('0.9.0');
    const isNativeFeatureSupported = await loadHelper();

    await expect(isNativeFeatureSupported('0.8.0')).resolves.toBe(true);
    await expect(isNativeFeatureSupported('0.9.0')).resolves.toBe(true);
    expect(native.invoke).toHaveBeenCalledOnce();
  });

  it('reports a corrupted native version as an explicit semver error', async () => {
    native.invoke.mockResolvedValueOnce('corrupted');
    const isNativeFeatureSupported = await loadHelper();

    await expect(isNativeFeatureSupported('0.8.0')).rejects.toThrow(/native.*semver/i);
  });
});
