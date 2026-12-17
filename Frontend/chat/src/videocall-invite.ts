/**
 * The markdown a video call invitation puts in the message box.
 *
 * The caller supplies the room id and the origin so this is a pure string operation: a room
 * has no server-side existence before somebody joins, so a fresh UUID is all an invitation
 * needs. The link text is also the sentence the reader sends, which makes the whole message a
 * clickable link while the markdown stays readable in the compose box.
 */
export function videocall_invite(room_id: string, origin: string): string {
  const base = origin.replace(/\/$/, "");
  const url = `${base}/videocall/?room=${encodeURIComponent(room_id)}`;
  return `[Join me in this videocall room](${url})`;
}
