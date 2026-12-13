declare global {
  interface Window {
    __TAURI__?: {
      core: {
        invoke(
          command: string,
          args: Record<string, unknown>,
        ): Promise<unknown>;
      };
    };
    __PM_VAULT_DOCUMENT__?: string;
  }
}

export type VaultAction =
  | 'desktop_create_sample'
  | 'desktop_create_backup'
  | 'desktop_unlock_sample'
  | 'desktop_lock';

export type RestoreAction =
  | 'desktop_preview_restore'
  | 'desktop_confirm_restore'
  | 'desktop_cancel_restore';

type Command =
  | VaultAction
  | RestoreAction
  | 'desktop_vault_status'
  | 'desktop_list_records'
  | 'desktop_get_record'
  | 'desktop_save_record'
  | 'desktop_get_settings'
  | 'desktop_save_settings'
  | 'desktop_generate_sample';

export async function invokeDesktop<T = unknown>(
  command: Command,
  args: { admission?: string; payload?: object } = {},
): Promise<T> {
  const bridge = window.__TAURI__?.core;
  const document = window.__PM_VAULT_DOCUMENT__;
  if (!bridge || !document)
    throw new Error('Desktop command bridge unavailable');
  return (await bridge.invoke(command, { ...args, document })) as T;
}
