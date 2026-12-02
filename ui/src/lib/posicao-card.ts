export interface Posicao { x: number; y: number }

/** Busca a posição livre mais próxima entre as bordas da área e dos obstáculos. */
export function posicionarCard(alvo: Posicao, area: DOMRect, card: DOMRect, obstaculos: DOMRect[]): Posicao {
  const margem = 10;
  const maxX = Math.max(margem, area.width - card.width - margem);
  const maxY = Math.max(margem, area.height - card.height - margem);
  const x = (v: number) => Math.max(margem, Math.min(maxX, v));
  const y = (v: number) => Math.max(margem, Math.min(maxY, v));
  const caixas = obstaculos.map((r) => ({
    esquerda: r.left - area.left - margem,
    direita: r.right - area.left + margem,
    topo: r.top - area.top - margem,
    fundo: r.bottom - area.top + margem,
  }));
  const xs = [x(alvo.x), margem, maxX];
  const ys = [y(alvo.y), margem, maxY];
  for (const caixa of caixas) {
    xs.push(x(caixa.esquerda - card.width), x(caixa.direita));
    ys.push(y(caixa.topo - card.height), y(caixa.fundo));
  }
  let melhor = { x: x(alvo.x), y: y(alvo.y) };
  let distancia = Infinity;
  for (const px of xs) {
    for (const py of ys) {
      const d = (px - alvo.x) ** 2 + (py - alvo.y) ** 2;
      if (d >= distancia || caixas.some((r) =>
        px < r.direita && px + card.width > r.esquerda && py < r.fundo && py + card.height > r.topo,
      )) continue;
      melhor = { x: px, y: py };
      distancia = d;
    }
  }
  return melhor;
}
