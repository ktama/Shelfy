/**
 * 日本語入力の変換中に押されたキーか。
 * 変換を確定する Enter や取り消す Escape を、画面の操作として扱わないために使う。
 */
export function isComposing(event: Pick<KeyboardEvent, "isComposing" | "keyCode">): boolean {
  // 変換の始まりと終わりでは isComposing が立たないことがある。そのときも keyCode は 229 になる。
  return event.isComposing || event.keyCode === 229;
}
