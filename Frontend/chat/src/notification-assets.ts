/**
 * The images a chat notification shows.
 *
 * The file names carry what they are rather than only their role: browsers cache notification
 * images by URL, so replacing the art under an old name can leave the previous image (or a
 * failed fetch) in place. A new image needs a new URL.
 */
export const NOTIFICATION_ICON = "/chat/notification-chat-icon.png";
export const NOTIFICATION_BADGE = "/chat/notification-tulip-badge.png";
