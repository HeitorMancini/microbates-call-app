export interface VerificationChallenge {
  status: 'verification_required';
  verificationId: string;
  verificationToken: string;
  generation: number;
  codeLength: 6;
  expiresAt: string;
  resendAvailableAt: string;
  delivery: 'sent' | 'failed' | 'unknown';
}

export type PendingRegistration = Omit<VerificationChallenge, 'verificationToken'>;
export type VerifyEmailOutcome = 'signedIn' | 'retry' | 'loginRequired' | 'restartRequired';
export type ResendVerificationOutcome = 'ready' | 'retry' | 'restartRequired';

function isTimestamp(value: unknown): value is string {
  return typeof value === 'string'
    && /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})$/.test(value)
    && Number.isFinite(Date.parse(value));
}

export function parsePendingRegistration(value: unknown): PendingRegistration | null {
  if (!value || typeof value !== 'object') return null;
  const v = value as Record<string, unknown>;
  if (v.status !== 'verification_required' || typeof v.verificationId !== 'string' || !v.verificationId
    || typeof v.generation !== 'number' || !Number.isSafeInteger(v.generation) || v.generation < 1
    || v.codeLength !== 6 || !isTimestamp(v.expiresAt) || !isTimestamp(v.resendAvailableAt)
    || (v.delivery !== 'sent' && v.delivery !== 'failed' && v.delivery !== 'unknown')) return null;
  return {
    status:'verification_required',verificationId:v.verificationId,generation:v.generation,codeLength:6,
    expiresAt:v.expiresAt,resendAvailableAt:v.resendAvailableAt,delivery:v.delivery,
  };
}
