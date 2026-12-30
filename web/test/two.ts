/** Two machines that Lifeline moved after one power cut: results/manual-2026-12-26-lifeline/cut-085751/recoveries/. */
import { type Recovery, STEPS } from "../src/live/contract.ts";

const moved = (id: string, machine: string, point: string, times: [suspected: string, fencing: string, choosing: string, retiring: string, restoring: string, rerouting: string, done: string]): Recovery => ({
  id, machine, from: "worker-0", to: "worker-1", point, result: "done", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, heard: null,
  steps: times.map((at, n) => ({ step: STEPS[n]!, at: Date.parse(`2026-12-26T08:59:${at}Z`) })),
});
export const two: Recovery[] = [
  moved("rec_0001", "shop-0", "pnt_85a55eac801f4b7ad443", ["14.122", "16.624", "16.682", "16.721", "16.746", "17.694", "19.749"]),
  moved("rec_0002", "shop-1", "pnt_5313ed62cf563daea135", ["14.122", "16.624", "16.772", "16.777", "16.809", "17.891", "19.799"]),
];
