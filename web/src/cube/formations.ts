/**
 * Twelve known patterns, in a loop. `next` is a real way to turn the cube from one to the one after it.
 * The turns were found with a solver and checked, so the cube never jumps. Each pattern is turned the way round in which
 * it shows best. Which side has which colour is in the scene, next to TONES.
 */
export const START = "R2 L2 U2 D2 F2 B2"; // from solved to the first one

export const FORMATIONS: { name: string; next: string }[] = [
  { name: "Checkerboard", next: "B2 F2 D2 U2 L2 R2 L R F B U' D' L' R'" },
  { name: "Tetris", next: "D U L2 D' L2 R2 U2 B2 F2 U' R2 B' F' L' R' D' U'" },
  { name: "Cross", next: "B F R L U D R2 B F U2 B' R2 L2 U2 D2 F' L2 U2 F2" },
  { name: "Kilt", next: "R2 D B2 F2 L2 R2 U F2 D2 F2 U2 R B' F' D' U L' R' D2 U2 F'" },
  { name: "Plummer's cross", next: "R B2 F2 U2 D2 L U2 B F R2 L2 B R2 L2 U2 D2 B' D2" },
  { name: "Six Ts", next: "L U' R2 L B2 F' D B D2 B D2 R2 F' U2 D2 F' R2 U2 F'" },
  { name: "Twister", next: "D2 F2 D L2 U' B2 L2 F2 U F2 U' L2 U2 B U' L2 R2 F' R D F'" },
  { name: "Cube in a cube", next: "U D R2 F R2 F2 R U2 D2 R D R2 U' F2 B2 L2 U' L2 D' L2 U' B2" },
  { name: "Nested cubes", next: "R' B' F R L B R L U L2 D2 B' U2 L2 B' D2 F' L2 B2 U2 D2" },
  { name: "Gift box", next: "R L F B R L U D R2 L2 F2 U R2 L2 F2 B2 D B2" },
  { name: "Superflip", next: "U L' F' U' F B R' F U R L2 F2 L2 U' R2 U F2 L2 U2 B2 U2" },
  { name: "Anaconda", next: "D B R' B' U D' R U' L R' F U F' L' R2 L2 U2 D2 F2 B2" },
];
