import { blobatar } from 'blobatar';
import { contrasteEntre, corDoBlob, destaqueDe, destaqueExato, type Destaque } from './cor';

const NEUTRO = { cor: '#6a6a72', texto: '#ececf0' };

export function destaqueDoPerfil(username: string, accentColor: string | null): Destaque {
  return accentColor && /^#[0-9a-f]{6}$/i.test(accentColor)
    ? destaqueExato(accentColor)
    : destaqueDe(corDoBlob(blobatar(username)));
}

/** Aplica a cor de destaque do usuário (ou o neutro) nos tokens do app inteiro. */
export function aplicarDestaque(d: Pick<Destaque, 'cor' | 'texto'> | null) {
  const { cor, texto } = d ?? NEUTRO;
  const raiz = document.documentElement.style;
  raiz.setProperty('--color-valvula', cor);
  raiz.setProperty('--color-valvula-texto', texto);
  raiz.setProperty('--color-valvula-fundo', `color-mix(in srgb, ${cor} 22%, #0b0b0d)`);
  const rgb = parseInt(cor.slice(1), 16);
  const mistura = '#' + [16, 8, 0].map((shift, i) =>
    Math.round(((rgb >> shift) & 255) * 0.22 + [11, 11, 13][i] * 0.78).toString(16).padStart(2, '0'),
  ).join('');
  const legivel = ['#0b0b0d', '#1c1c20', '#2c2c32', mistura].every((fundo) => contrasteEntre(cor, fundo) >= 4.5);
  raiz.setProperty('--color-valvula-legivel', legivel ? cor : '#ececf0');
}
