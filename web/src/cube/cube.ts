/**
 * The cube itself: 26 pieces and the turns that move them. No drawing here.
 *
 * Space is right-handed: x is right (R), y is up (U), z is towards you (F).
 * A piece keeps one 3x3 matrix of whole numbers, the product of every turn it has been through.
 * It says where the piece is (matrix times home) and which way it faces, so nothing else needs storing.
 */

/** Three rows of three, one after the other. */
export type Matrix = number[];
/** One matrix for each of the 26 pieces. */
export type State = Matrix[];
/** One or two layers on the same axis that turn at the same moment, in quarter turns. */
export type Beat = { axis: number; turns: { layer: number; turns: number }[] };

export const HOMES: number[][] = [];
for (let y = 1; y >= -1; y--) for (let z = 1; z >= -1; z--) for (let x = -1; x <= 1; x++) if (x || y || z) HOMES.push([x, y, z]);

/** axis, which layer along it, and quarter turns (right-hand rule) for one clockwise turn of each face */
const FACES: Record<string, [axis: number, layer: number, way: number]> = { U: [1, 1, -1], D: [1, -1, 1], R: [0, 1, -1], L: [0, -1, 1], F: [2, 1, -1], B: [2, -1, 1] };

const IDENTITY = [1, 0, 0, 0, 1, 0, 0, 0, 1]; // rows
export const solved = (): State => HOMES.map(() => [...IDENTITY]);
export const copy = (state: State): State => state.map((m) => [...m]);
export const same = (a: State, b: State) => a.every((m, i) => m.every((n, j) => n === b[i][j]));

export const times = (a: Matrix, b: Matrix): Matrix => {
  const out = new Array<number>(9);
  for (let r = 0; r < 3; r++) for (let c = 0; c < 3; c++) out[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
  return out;
};
export const apply = (m: Matrix, v: number[]) => [0, 3, 6].map((r) => m[r] * v[0] + m[r + 1] * v[1] + m[r + 2] * v[2]);

/** Rotation about x, y or z by an angle. */
export function spin(axis: number, angle: number): Matrix {
  const c = Math.cos(angle), s = Math.sin(angle);
  return axis === 0 ? [1, 0, 0, 0, c, -s, 0, s, c] : axis === 1 ? [c, 0, s, 0, 1, 0, -s, 0, c] : [c, -s, 0, s, c, 0, 0, 0, 1];
}
const quarter = (axis: number, turns: number) => spin(axis, (turns * Math.PI) / 2).map(Math.round);

/** Which layer along an axis a piece is in right now. */
export const layerOf = (state: State, i: number, axis: number) => Math.round(apply(state[i], HOMES[i])[axis]);

/** "R U2 F'" becomes turns. Neighbours on the same axis move together, as one beat. */
export function beats(text: string): Beat[] {
  const out: Beat[] = [];
  for (const word of text.trim().split(/\s+/).filter(Boolean)) {
    const [axis, layer, way] = FACES[word[0]];
    const turn = { layer, turns: way * (word[1] === "2" ? 2 : word[1] === "'" ? -1 : 1) };
    const last = out.at(-1);
    if (last && last.axis === axis && !last.turns.some((t) => t.layer === layer)) last.turns.push(turn);
    else out.push({ axis, turns: [turn] });
  }
  return out;
}

export function turn(state: State, beat: Beat): State {
  for (const { layer, turns } of beat.turns) {
    const q = quarter(beat.axis, turns);
    const moving = state.map((_, i) => layerOf(state, i, beat.axis) === layer);
    state.forEach((m, i) => { if (moving[i]) state[i] = times(q, m); });
  }
  return state;
}

export const play = (state: State, list: Beat[]) => list.reduce(turn, copy(state));

/** The same way back. */
export const undo = (list: Beat[]): Beat[] => [...list].reverse().map((b) => ({ axis: b.axis, turns: b.turns.map((t) => ({ layer: t.layer, turns: -t.turns })) }));

/** A muddle that never turns the same axis twice in a row. */
export function muddle(count: number, random = Math.random): Beat[] {
  const list: Beat[] = [];
  let before = -1;
  while (list.length < count) {
    const axis = Math.floor(random() * 3);
    if (axis === before) continue;
    before = axis;
    const layer = random() < 0.5 ? 1 : -1, turns = random() < 0.5 ? 1 : -1;
    list.push({ axis, turns: random() < 0.3 ? [{ layer, turns }, { layer: -layer, turns: random() < 0.5 ? turns : -turns }] : [{ layer, turns }] });
  }
  return list;
}

/** Colour of every sticker as a 54-letter string, in the order solvers use: U R F D L B. */
export function facelets(state: State): string {
  const at = new Map(state.map((m, i) => [apply(m, HOMES[i]).map(Math.round).join(), m]));
  const names: [string, number[]][] = [["R", [1, 0, 0]], ["L", [-1, 0, 0]], ["U", [0, 1, 0]], ["D", [0, -1, 0]], ["F", [0, 0, 1]], ["B", [0, 0, -1]]];
  const colour = (pos: number[], dir: number[]) => {
    const m = at.get(pos.join())!;
    const own = [0, 1, 2].map((c) => m[c] * dir[0] + m[3 + c] * dir[1] + m[6 + c] * dir[2]); // turned back into the piece's own frame
    return names.find(([, n]) => n.every((k, j) => k === Math.round(own[j])))![0];
  };
  const n = [-1, 0, 1], p = [1, 0, -1], out: string[] = [];
  for (const z of n) for (const x of n) out.push(colour([x, 1, z], [0, 1, 0]));
  for (const y of p) for (const z of p) out.push(colour([1, y, z], [1, 0, 0]));
  for (const y of p) for (const x of n) out.push(colour([x, y, 1], [0, 0, 1]));
  for (const z of p) for (const x of n) out.push(colour([x, -1, z], [0, -1, 0]));
  for (const y of p) for (const z of n) out.push(colour([-1, y, z], [-1, 0, 0]));
  for (const y of p) for (const x of p) out.push(colour([x, y, -1], [0, 0, -1]));
  return out.join("");
}
