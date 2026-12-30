/**
 * 行が見える範囲に収まる、いちばん近いスクロール位置を返す。
 * もう見えているなら、いまの位置をそのまま返す。
 */
export function scrollToReveal(
  rowTop: number,
  rowBottom: number,
  scrollTop: number,
  viewport: number,
): number {
  // 行が範囲より高いときも、行の先頭は見えるようにする
  if (rowTop < scrollTop || rowBottom - rowTop > viewport) return rowTop;
  if (rowBottom > scrollTop + viewport) return rowBottom - viewport;
  return scrollTop;
}
