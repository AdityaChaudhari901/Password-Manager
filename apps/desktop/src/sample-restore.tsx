import type { Ref } from 'react';
import type { RestoreAction } from './desktop-ipc';

export type RestorePreview = {
  token: string;
  vault_id: string;
  created_at: number;
  credentials: number;
  expires_in_ms: number;
};

export function isRestorePreview(result: unknown): result is RestorePreview {
  if (!result || typeof result !== 'object') return false;
  return (
    'token' in result &&
    typeof result.token === 'string' &&
    result.token.length === 36 &&
    'vault_id' in result &&
    typeof result.vault_id === 'string' &&
    result.vault_id.length === 36 &&
    'created_at' in result &&
    typeof result.created_at === 'number' &&
    'credentials' in result &&
    typeof result.credentials === 'number' &&
    Number.isSafeInteger(result.credentials) &&
    result.credentials >= 0 &&
    'expires_in_ms' in result &&
    typeof result.expires_in_ms === 'number' &&
    Number.isSafeInteger(result.expires_in_ms) &&
    result.expires_in_ms > 0 &&
    result.expires_in_ms <= 300_000
  );
}

export function SampleRestore({
  replacing,
  preview,
  pending,
  working,
  status,
  picker,
  reviewHeading,
  onAction,
}: {
  replacing: boolean;
  preview?: RestorePreview;
  pending?: RestoreAction;
  working: boolean;
  status: string;
  picker: Ref<HTMLButtonElement>;
  reviewHeading: Ref<HTMLHeadingElement>;
  onAction: (action: RestoreAction) => void;
}) {
  const created = preview ? new Date(preview.created_at * 1000) : undefined;
  return (
    <section
      className="sample-restore"
      aria-labelledby="sample-restore-heading"
    >
      <h2 id="sample-restore-heading">Restore an encrypted backup</h2>
      {preview ? (
        <div className="sample-restore-review">
          <h3 ref={reviewHeading} tabIndex={-1}>
            Review this backup
          </h3>
          <dl>
            <dt>Created</dt>
            <dd>
              {created && Number.isFinite(created.getTime())
                ? created.toLocaleString()
                : 'Date unavailable'}
            </dd>
            <dt>Vault ID</dt>
            <dd>{preview.vault_id}</dd>
            <dt>Sample logins</dt>
            <dd>{preview.credentials}</dd>
          </dl>
          <p>
            {replacing
              ? 'Restoring makes this backup the active sample vault. Your previous encrypted vault is kept.'
              : 'Confirm to set up this device with the verified sample backup. The restored vault starts locked.'}
          </p>
          <div className="sample-restore-actions">
            <button
              type="button"
              disabled={working}
              onClick={() => onAction('desktop_confirm_restore')}
            >
              Restore sample vault
            </button>
            <button
              type="button"
              disabled={working}
              onClick={() => onAction('desktop_cancel_restore')}
            >
              Cancel restore
            </button>
          </div>
        </div>
      ) : (
        <button
          ref={picker}
          type="button"
          disabled={working}
          onClick={() => onAction('desktop_preview_restore')}
        >
          {pending === 'desktop_preview_restore'
            ? 'Verifying backup…'
            : 'Choose backup file'}
        </button>
      )}
      <p className="sample-backup-status" role="status">
        {status}
      </p>
    </section>
  );
}
