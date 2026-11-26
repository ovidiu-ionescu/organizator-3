/**
 * Camera and microphone acquisition.
 *
 * A participant without a working camera is still a participant: they can watch and listen, and
 * they can still type. So each fallback keeps whatever the browser will give, and version four —
 * nothing at all — is a receive-only call rather than a failure to join.
 */

import { log_debug, log_info, log_warn } from "./log";

export type MediaResult = {
  stream: MediaStream | null;
  /** What the participant should be told about a partial result, if anything. */
  note: string | null;
};

const track_summary = (stream: MediaStream): string[] =>
  stream.getTracks().map((track) => `${track.kind}:${track.label || "unlabelled"}`);

export async function acquire_media(): Promise<MediaResult> {
  log_debug("requesting camera and microphone");
  if (navigator.mediaDevices?.getUserMedia === undefined) {
    return {
      stream: null,
      note: "This browser cannot capture media on this page. Joining in listen-only mode.",
    };
  }

  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: true });
    log_info("camera and microphone started", { tracks: track_summary(stream) });
    return { stream, note: null };
  } catch (error) {
    const full_failure = error;
    log_warn("camera and microphone request failed", {
      name: error instanceof Error ? error.name : "unknown",
      message: error instanceof Error ? error.message : String(error),
    });
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      log_warn("joining with audio only", { tracks: track_summary(stream) });
      return {
        stream,
        note: `Camera unavailable — joining with audio only. ${describe_media_error(full_failure)}`,
      };
    } catch (audio_error) {
      log_debug("audio-only request failed", {
        name: audio_error instanceof Error ? audio_error.name : "unknown",
      });
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ video: true });
        log_warn("joining with video only", { tracks: track_summary(stream) });
        return {
          stream,
          note: `Microphone unavailable — joining with video only. ${describe_media_error(full_failure)}`,
        };
      } catch (video_error) {
        log_warn("no camera or microphone; joining in listen-only mode", {
          name: video_error instanceof Error ? video_error.name : "unknown",
          message: video_error instanceof Error ? video_error.message : String(video_error),
        });
        return {
          stream: null,
          note: `Joining in listen-only mode. ${describe_media_error(full_failure)}`,
        };
      }
    }
  }
}

function describe_media_error(error: unknown): string {
  const name = error instanceof DOMException ? error.name : "";
  switch (name) {
    case "NotAllowedError":
    case "SecurityError":
      return "Camera and microphone access was blocked.";
    case "NotFoundError":
    case "DevicesNotFoundError":
      return "No camera or microphone was found.";
    case "NotReadableError":
    case "TrackStartError":
      return "The camera or microphone is already in use.";
    default:
      return "The camera and microphone could not be started.";
  }
}

export function track_for(stream: MediaStream | null, kind: "audio" | "video"): MediaStreamTrack | null {
  if (stream === null) return null;
  return stream.getTracks().find((track) => track.kind === kind) ?? null;
}

export function set_track_enabled(
  stream: MediaStream | null,
  kind: "audio" | "video",
  enabled: boolean,
): void {
  for (const track of stream?.getTracks() ?? []) {
    if (track.kind === kind) track.enabled = enabled;
  }
}

export function stop_stream(stream: MediaStream | null): void {
  for (const track of stream?.getTracks() ?? []) track.stop();
}
