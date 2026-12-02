import { describe, expect, it, vi } from 'vitest';
import { ApiError, createAuthedRequest, request } from './serverApi';

describe('typed verification errors', () => {
  it('preserves recovery metadata but does not refresh public requests', async () => {
    const fetcher = vi.fn<typeof fetch>(async () => new Response(JSON.stringify({
      error:'Aguarde.',code:'verification_rate_limited',retryAfterSeconds:45,
      challenge:{generation:2},
    }),{status:429}));
    try {
      await request(fetcher,'https://api.test','/auth/email-verification/resend',{body:{generation:1}});
      expect.unreachable();
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError);
      expect(error).toMatchObject({status:429,message:'Aguarde.',code:'verification_rate_limited',retryAfterSeconds:45,challenge:{generation:2}});
    }
    expect(fetcher).toHaveBeenCalledTimes(1);
    expect(fetcher.mock.calls[0][1]?.headers).not.toHaveProperty('authorization');
  });

  it('retains existing authenticated refresh retry and two-argument errors', async () => {
    const fetcher = vi.fn().mockResolvedValueOnce(new Response('{"error":"expired"}',{status:401}))
      .mockResolvedValueOnce(new Response('{"ok":true}'));
    const getToken = vi.fn().mockResolvedValueOnce('old').mockResolvedValueOnce('new');
    expect(await createAuthedRequest('https://api.test',getToken,fetcher)('/rodas')).toEqual({ok:true});
    expect(getToken.mock.calls).toEqual([[],[true]]);
    expect(new ApiError(410,'Convite expirado.').message).toBe('Convite expirado.');
  });
});
