import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { criarAuth } from '../test/fabrica';
import PerfilPainel from './PerfilPainel.svelte';

afterEach(() => vi.restoreAllMocks());

describe('PerfilPainel', () => {
  it('mostra só avatar, nome e o lápis até abrir o popover', async () => {
    const auth = criarAuth();
    const user = userEvent.setup();
    render(PerfilPainel, { auth });
    expect(screen.getByText('Ana')).toBeInTheDocument();
    expect(screen.getByTestId('avatar-blob')).toBeInTheDocument();
    expect(screen.queryByText(/trocar foto|cor de destaque/i)).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Editar perfil' }));
    expect(screen.getByText(/trocar foto/i)).toBeInTheDocument();
    expect(screen.getByText(/cor de destaque/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /configurações completas/i })).toBeInTheDocument();
  });

  it('o lápis alterna o popover e Esc fecha devolvendo o foco', async () => {
    const auth = criarAuth();
    const user = userEvent.setup();
    render(PerfilPainel, { auth });
    const lapis = screen.getByRole('button', { name: 'Editar perfil' });
    expect(lapis).toHaveAttribute('aria-expanded', 'false');

    await user.click(lapis);
    expect(lapis).toHaveAttribute('aria-expanded', 'true');
    await user.click(lapis);
    expect(screen.queryByText(/trocar foto/i)).toBeNull();

    await user.click(lapis);
    await user.keyboard('{Escape}');
    expect(screen.queryByText(/trocar foto/i)).toBeNull();
    expect(lapis).toHaveFocus();
  });

  it('usa a foto do próprio usuário quando há avatar', async () => {
    const auth = criarAuth({ hasAvatar: true });
    render(PerfilPainel, { auth });
    const foto = await screen.findByTestId('avatar-foto');
    expect(foto).toHaveAttribute('src', 'blob:u-eu-eu-0');
  });

  it('nome longo, foto e username permanecem identidades distintas', async () => {
    const auth = criarAuth({ displayName: 'Um nome de exibição longo sem mudar o identificador', hasAvatar: true });
    render(PerfilPainel, { auth });
    expect(await screen.findByTestId('avatar-foto')).toHaveAttribute('src', 'blob:u-eu-eu-0');
    expect(screen.getByText(auth.user!.displayName)).toBeInTheDocument();
    expect(screen.getByText('@ana')).toBeInTheDocument();
    auth.user = { ...auth.user!, displayName: 'Outro nome' };
    expect(await screen.findByText('Outro nome')).toBeInTheDocument();
    expect(screen.getByText('@ana')).toBeInTheDocument();
  });
});

describe('PerfilEditar (popover)', () => {
  async function abrir(auth = criarAuth(), onconfiguracoes = vi.fn()) {
    const user = userEvent.setup({ applyAccept: false });
    render(PerfilPainel, { auth, onconfiguracoes });
    await user.click(screen.getByRole('button', { name: 'Editar perfil' }));
    return { auth, user, onconfiguracoes };
  }

  it('trocar o nome chama updateProfile com o nome aparado ao apertar Enter', async () => {
    const auth = criarAuth();
    const salvar = vi.spyOn(auth, 'updateProfile').mockImplementation(async (patch) => {
      auth.user = { ...auth.user!, displayName: patch.displayName ?? auth.user!.displayName };
      return true;
    });
    const { user } = await abrir(auth);
    const campo = screen.getByLabelText('Nome de exibição');
    await user.clear(campo);
    await user.type(campo, '  Ana Maria  {Enter}');
    expect(salvar).toHaveBeenCalledWith({ displayName: 'Ana Maria' });
    await waitFor(() => expect(screen.getByText('Ana Maria', { selector: 'strong' })).toBeInTheDocument());
  });

  it('mantém o nome antigo e avisa quando o servidor recusa', async () => {
    const auth = criarAuth();
    vi.spyOn(auth, 'updateProfile').mockImplementation(async () => {
      auth.error = 'Nome indisponível.';
      return false;
    });
    const { user } = await abrir(auth);
    const campo = screen.getByLabelText('Nome de exibição');
    await user.clear(campo);
    await user.type(campo, 'Outro{Enter}');
    expect(await screen.findByRole('alert')).toHaveTextContent('Nome indisponível.');
    expect(auth.user?.displayName).toBe('Ana');
    expect(campo).toHaveValue('Ana');
  });

  it('nome vazio não chega a ser enviado', async () => {
    const auth = criarAuth();
    const salvar = vi.spyOn(auth, 'updateProfile');
    const { user } = await abrir(auth);
    const campo = screen.getByLabelText('Nome de exibição');
    await user.clear(campo);
    await user.type(campo, '   {Enter}');
    expect(salvar).not.toHaveBeenCalled();
    expect(screen.getByRole('alert')).toHaveTextContent(/1 a 64/);
  });

  it('cor chama updateProfile com o hex e "Cor do blob" envia null', async () => {
    const auth = criarAuth({ accentColor: '#ffb547' });
    const salvar = vi.spyOn(auth, 'updateProfile').mockResolvedValue(true);
    const { user } = await abrir(auth);
    expect(screen.getByRole('button', { name: 'Âmbar' })).toHaveAttribute('aria-pressed', 'true');

    await user.click(screen.getByRole('button', { name: 'Azul' }));
    expect(salvar).toHaveBeenLastCalledWith({ accentColor: '#6fa8ff' });
    await user.click(screen.getByRole('button', { name: 'Cor do blob' }));
    expect(salvar).toHaveBeenLastCalledWith({ accentColor: null });
  });

  it('rejeita text/plain e arquivos acima de 10 MiB sem enviar nada', async () => {
    const auth = criarAuth();
    const enviar = vi.spyOn(auth, 'uploadAvatar').mockResolvedValue(true);
    const { user } = await abrir(auth);
    const entrada = screen.getByLabelText(/trocar foto/i) as HTMLInputElement;

    await user.upload(entrada, new File(['oi'], 'a.txt', { type: 'text/plain' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/png, jpeg ou webp/i);

    const grande = new File([new Uint8Array(10 * 1024 * 1024 + 1)], 'g.png', { type: 'image/png' });
    await user.upload(entrada, grande);
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent(/10 MiB/));
    expect(enviar).not.toHaveBeenCalled();
  });

  it('envia a foto preparada e só então o servidor confirma', async () => {
    const auth = criarAuth();
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue({ width: 100, height: 100, close: vi.fn() }));
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: vi.fn() } as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((cb) => cb(new Blob(['x'], { type: 'image/webp' })));
    const enviar = vi.spyOn(auth, 'uploadAvatar').mockResolvedValue(true);
    await abrir(auth);
    const entrada = screen.getByLabelText(/trocar foto/i);
    await fireEvent.change(entrada, { target: { files: [new File(['x'], 'a.png', { type: 'image/png' })] } });
    await waitFor(() => expect(enviar).toHaveBeenCalledTimes(1));
    vi.unstubAllGlobals();
  });

  it('"Remover" fica desabilitado sem foto e habilitado com foto', async () => {
    const sem = criarAuth({ hasAvatar: false });
    await abrir(sem);
    expect(screen.getByRole('button', { name: 'Remover' })).toBeDisabled();
  });

  it('"Remover" funciona quando há foto', async () => {
    const auth = criarAuth({ hasAvatar: true });
    const remover = vi.spyOn(auth, 'removeAvatar').mockResolvedValue(true);
    const { user } = await abrir(auth);
    const botao = screen.getByRole('button', { name: 'Remover' });
    expect(botao).toBeEnabled();
    await user.click(botao);
    expect(remover).toHaveBeenCalled();
  });

  it('"Configurações completas" avisa a home e "Sair da conta" desloga', async () => {
    const auth = criarAuth();
    const sair = vi.spyOn(auth, 'signOut').mockResolvedValue();
    const { user, onconfiguracoes } = await abrir(auth);
    await user.click(within(screen.getByRole('dialog', { name: 'Editar perfil' })).getByRole('button', { name: 'Sair da conta' }));
    expect(sair).toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: /configurações completas/i }));
    expect(onconfiguracoes).toHaveBeenCalled();
  });
});
