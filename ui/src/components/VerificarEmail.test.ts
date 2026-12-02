import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import { AuthStore } from '../lib/auth.svelte';
import VerificarEmail from './VerificarEmail.svelte';

function response(body: unknown,status = 200) { return new Response(JSON.stringify(body),{status}); }
async function setup(delivery = 'sent', until = Date.now()-1000, failure?: string) {
  const fetcher = vi.fn<typeof fetch>(async (input) => {
    if (String(input).endsWith('/auth/register')) return response({
      status:'verification_required',verificationId:'pending-1',verificationToken:'private-proof',generation:1,
      codeLength:6,expiresAt:new Date(Date.now()+600_000).toISOString(),
      resendAvailableAt:new Date(until).toISOString(),delivery,
    },202);
    if (failure) return response({error:'Verificacao recusada.',code:failure},failure==='verification_consumed'?409:410);
    throw new TypeError('Network error');
  });
  const auth = new AuthStore('https://api.test',fetcher);
  await auth.signUp('ana','ana@example.test','goodpass1');
  const onvoltar = vi.fn();
  render(VerificarEmail,{auth,onvoltar});
  return {auth,fetcher,onvoltar};
}

describe('VerificarEmail', () => {
  it('ok_so_com_seis_sem_autosubmit', async () => {
    const {auth} = await setup();
    const verify = vi.spyOn(auth,'verifyEmail');
    const ok = screen.getByRole('button',{name:'OK'});
    expect(ok).toBeDisabled();
    await fireEvent.input(screen.getByLabelText('Dígito 1 de 6'),{target:{value:'000123'}});
    expect(ok).toBeEnabled();
    expect(verify).not.toHaveBeenCalled();
    await fireEvent.click(ok);
    await waitFor(()=>expect(verify).toHaveBeenCalledWith('000123'));
    await screen.findByRole('alert');
    expect((screen.getByLabelText('Dígito 1 de 6') as HTMLInputElement).value).toBe('0');
    expect(screen.getByRole('dialog')).toBeVisible();
  });

  it('reenviar_aguarda_servidor', async () => {
    const {auth} = await setup('sent',Date.now()+60_000);
    const resend = vi.spyOn(auth,'resendVerification');
    const button = screen.getByRole('button',{name:'Reenviar código'});
    expect(button).toBeDisabled();
    await fireEvent.click(button);
    expect(resend).not.toHaveBeenCalled();
  });

  it.each(['failed','unknown'])('does not claim delivery when provider is %s', async (delivery) => {
    await setup(delivery);
    expect(screen.queryByText(/envio aceito/i)).toBeNull();
    expect(screen.getByRole('status')).toHaveTextContent(delivery==='failed'?/não foi aceito/i:/não foi possível confirmar/i);
  });

  it.each([
    ['verification_consumed','login'],['registration_expired','register'],['verification_locked','register'],
  ] as const)('recovers %s to %s',async (failure,destination)=>{
    const {onvoltar,auth} = await setup('sent',Date.now()-1000,failure);
    await fireEvent.input(screen.getByLabelText('Dígito 1 de 6'),{target:{value:'000123'}});
    await fireEvent.click(screen.getByRole('button',{name:'OK'}));
    await waitFor(()=>expect(onvoltar).toHaveBeenCalledWith(destination));
    expect(auth.pendingRegistration).toBeNull();
  });

  it('close forgets the code and challenge',async()=>{
    const {auth,onvoltar} = await setup();
    await fireEvent.input(screen.getByLabelText('Dígito 1 de 6'),{target:{value:'000123'}});
    await fireEvent.click(screen.getByRole('button',{name:'Fechar'}));
    await waitFor(()=>expect(auth.pendingRegistration).toBeNull());
    expect(onvoltar).toHaveBeenCalledWith('register');
    expect(screen.queryByRole('textbox')).toBeNull();
  });
});
