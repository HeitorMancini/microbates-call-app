import { Room, RoomEvent, Track } from 'livekit-client';

export type CameraTracks = Record<string, Track>;
export type CameraListener = (tracks: CameraTracks) => void;

const CAMERA_PREFIX = 'viewer~camera~';
const CAMERA_EVENTS = [
  RoomEvent.TrackSubscribed,
  RoomEvent.TrackUnsubscribed,
  RoomEvent.TrackMuted,
  RoomEvent.TrackUnmuted,
  RoomEvent.TrackUnpublished,
  RoomEvent.ParticipantDisconnected,
  RoomEvent.Reconnected,
] as const;

/** A identidade auxiliar publica em nome da mesma pessoa que já está na roda. */
export function observeCameraTracks(room: Room, listener: CameraListener): () => void {
  const refresh = () => {
    const tracks = new Map<string, Track>();
    for (const participant of room.remoteParticipants.values()) {
      const publication = participant.getTrackPublication(Track.Source.Camera);
      if (!publication?.track || publication.isMuted) continue;
      const id = participant.identity;
      if (id.startsWith('viewer~') && !id.startsWith(CAMERA_PREFIX)) continue;
      if (!id.startsWith(CAMERA_PREFIX)) tracks.set(id, publication.track);
      else {
        const owner = id.slice(CAMERA_PREFIX.length);
        if (!tracks.has(owner)) tracks.set(owner, publication.track);
      }
    }
    listener(Object.fromEntries(tracks));
  };
  const clear = () => listener({});
  for (const event of CAMERA_EVENTS) room.on(event, refresh);
  room.on(RoomEvent.Disconnected, clear);
  refresh();
  return () => {
    for (const event of CAMERA_EVENTS) room.off(event, refresh);
    room.off(RoomEvent.Disconnected, clear);
  };
}
