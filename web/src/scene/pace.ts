const MOST = 2_400_000; // about a full HD screen, drawn once per frame
const FEWEST = 700_000;
const TOO_SLOW = 21; // milliseconds: a screen that shows 60 frames a second allows 16.7
const FRAMES = 45;

/**
 * Smooth matters more than sharp, so a computer that can't keep up gets fewer pixels to draw.
 * If fewer pixels don't make it faster, drawing wasn't the problem (a laptop saving power shows
 * 30 frames a second whatever we do), so it gets its sharp picture back for good.
 */
export class Pace {
  pixels = MOST;
  private frames = 0;
  private total = 0;
  private before: { pixels: number; ms: number } | null = null;
  private settled = false;

  /** Give it the time since the last frame, and how many pixels that frame had. True when `pixels` has changed. */
  frame(ms: number, drawn: number): boolean {
    if (this.settled || ms > 100) return false; // over 100 is a hidden tab or a pause, not a slow picture
    this.total += ms;
    if (++this.frames < FRAMES) return false;
    const average = this.total / this.frames;
    this.frames = this.total = 0;
    if (this.before && average > this.before.ms * 0.92) {
      this.pixels = this.before.pixels;
      this.settled = true;
      return true;
    }
    if (average <= TOO_SLOW || drawn <= FEWEST) { this.before = null; return false; }
    this.before = { pixels: this.pixels, ms: average };
    this.pixels = Math.max(FEWEST, drawn * 0.7);
    return true;
  }
}
