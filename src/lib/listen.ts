// How pages hear the backend's events: what one says of a failure is made plain, as in a reply.
import { listen as heard, type EventCallback } from "@tauri-apps/api/event";
import { plainReply } from "./plain.ts";

export const listen = <T>(name: string, on: EventCallback<T>) =>
  heard<T>(name, (e) => {
    plainReply(e.payload);
    on(e);
  });
