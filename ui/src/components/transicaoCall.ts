type Itens = Map<string, DOMRect>;

function elementos(raiz: HTMLElement) {
  const mapa = new Map<string, HTMLElement>();
  for (const item of raiz.querySelectorAll<HTMLElement>('[data-flip], [data-participant-id]')) {
    const alvo = item.querySelector<HTMLElement>('.avatar') ?? item;
    if (alvo.offsetWidth) mapa.set(item.dataset.flip ?? 'avatar-' + item.dataset.participantId, alvo);
  }
  return mapa;
}

export function medirItens(raiz?: HTMLElement): Itens {
  const caixas: Itens = new Map();
  if (raiz) {
    for (const [id, alvo] of elementos(raiz)) caixas.set(id, alvo.getBoundingClientRect());
  }
  return caixas;
}

export function moverItens(inicio: Itens, destino: HTMLElement, abrindo: boolean,
  tempo: KeyframeAnimationOptions, animacoes: Animation[]) {
  const alvos = elementos(destino);
  const fim = medirItens(destino);
  for (const [id, alvo] of alvos) {
    const de = inicio.get(id);
    const para = fim.get(id);
    if (!para?.width || !para.height) continue;
    if (!de) {
      animacoes.push(alvo.animate([{ opacity: 0, scale: '0.96' }, { opacity: 1, scale: '1' }],
        { duration: 180, delay: 220, fill: 'both' }));
      continue;
    }
    const x = de.x - para.x + (de.width - para.width) / 2;
    const y = de.y - para.y + (de.height - para.height) / 2;
    // O recorte da barra cresce sem escalar os controles filhos.
    if (id === 'barra') {
      const inset = (para.height - de.height) / 2;
      animacoes.push(alvo.animate([
        { clipPath: `inset(${inset}px 0 round 16px)` },
        { clipPath: 'inset(0 round 0px)' },
      ], tempo));
      continue;
    }
    const escala = Math.min(de.width / para.width, de.height / para.height);
    animacoes.push(alvo.animate([
      { translate: `${x}px ${y}px`, scale: String(escala) },
      { translate: '0px 0px', scale: '1' },
    ], tempo));
  }
  const exclusivos = abrindo
    ? '.voltar-home, .chat, .alca, .convidar, [aria-label="Configurações"], .nome'
    : '[data-abrir-call], .excedente, .participante-previa > span:last-child';
  for (const item of destino.querySelectorAll(exclusivos)) {
    animacoes.push(item.animate([{ opacity: 0 }, { opacity: 1 }],
      { duration: 180, delay: 220, fill: 'both' }));
  }
}
