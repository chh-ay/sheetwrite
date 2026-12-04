import { createSignal } from "solid-js";

/**
 * How many items the dashboard holds, shared by the stage and the header fact;
 * `null` until the live dashboard reports it.
 */
export const [itemCount, setItemCount] = createSignal<number | null>(null);
