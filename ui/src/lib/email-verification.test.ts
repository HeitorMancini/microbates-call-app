import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMockServerApi } from './mock';
import { parsePendingRegistration } from './email-verification';
import { request, ApiError } from './serverApi';

afterEach(() => vi.useRealTimers());

describe('verification contract', () => {
  it('whitelists metadata and rejects malformed recovery challenges', () => {
    const value = {
      status:'verification_required',verificationId:'pending-1',generation:2,codeLength:6,
      expiresAt:'2026-12-01T10:00:00Z',resendAvailableAt:'2026-12-01T09:51:00Z',delivery:'unknown',
    };
    expect(parsePendingRegistration({...value,verificationToken:'private',code:'000124'})).toEqual(value);
    for (const invalid of [null,{}, {...value,generation:0}, {...value,codeLength:5},
      {...value,expiresAt:'tomorrow'}, {...value,resendAvailableAt:'2026-12-01'},
      {...value,delivery:'delivered'}]) expect(parsePendingRegistration(invalid)).toBeNull();
  });

  it('fake requires proof, rotates its code and preserves demo login', async () => {
    vi.useFakeTimers();
    const fake = createMockServerApi('https://fake.test');
    const call = (path: string,body: unknown) => request<Record<string,unknown>>(fake,'https://fake.test',path,{body});
    const challenge = await call('/auth/register',{
      username:'ana',email:'ana@example.test',password:'goodpass1',verificationFlow:'email-code-v1',
    });
    expect(challenge.status).toBe('verification_required');
    expect(challenge.accessToken).toBeUndefined();
    expect(challenge.code).toBeUndefined();
    await expect(call('/auth/login',{email:'ana@example.test',password:'goodpass1'})).rejects.toBeInstanceOf(ApiError);
    const proof = {verificationId:challenge.verificationId,verificationToken:challenge.verificationToken,generation:1};
    vi.setSystemTime(Date.now()+61_000);
    const next = await call('/auth/email-verification/resend',proof);
    expect(next.verificationToken).toBeUndefined();
    expect(next.generation).toBe(2);
    await expect(call('/auth/email-verification/verify',{...proof,generation:2,code:'000123'}))
      .rejects.toMatchObject({code:'verification_invalid'});
    const confirmed = await call('/auth/email-verification/verify',{...proof,generation:2,code:'000124'});
    expect(confirmed.accessToken).toEqual(expect.any(String));
    await expect(call('/auth/email-verification/verify',{...proof,generation:2,code:'000124'}))
      .rejects.toMatchObject({code:'verification_consumed'});
    expect((await call('/auth/login',{email:'ana@example.test',password:'goodpass1'})).accessToken).toEqual(expect.any(String));
    expect((await call('/auth/login',{email:'demo@sheeshcord.app',password:'sheeshcord123'})).accessToken).toEqual(expect.any(String));
  });
});
