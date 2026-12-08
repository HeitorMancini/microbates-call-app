import { invoke, isTauri } from '@tauri-apps/api/core';
import { gte, valid } from 'semver';

let nativeVersionPromise: Promise<string | null> | undefined;

async function lookupNativeVersion(): Promise<string | null> {
  try {
    return await invoke<string>('get_native_version');
  } catch {
    try {
      return await invoke<string>('app_version');
    } catch {
      return null;
    }
  }
}

export async function isNativeFeatureSupported(minVersion: string): Promise<boolean> {
  const minimum = valid(minVersion);
  if (!minimum) throw new Error(`Invalid requested semver: ${minVersion}`);
  if (!isTauri()) return false;

  nativeVersionPromise ??= lookupNativeVersion();
  const currentVersion = await nativeVersionPromise;
  if (currentVersion === null) return false;

  const current = valid(currentVersion);
  if (!current) throw new Error(`Invalid native semver response: ${currentVersion}`);
  return gte(current, minimum);
}
