// The host's clock seen from here. Shared timers are dated by the host; two computers rarely
// agree to the second, so each state carries the host's time and we keep the offset.
// A message spends some time on the network: the sample with the least delay is the largest
// (host time − local time), so the estimate keeps the largest of the recent samples.

const KEEP = 8;

export class HostClock {
  private samples: number[] = [];

  /** A message the host stamped with `hostNow` arrived at local time `localNow`. */
  sample(hostNow: unknown, localNow: number) {
    if (typeof hostNow !== "number" || !Number.isFinite(hostNow)) return;
    const d = hostNow - localNow;
    // More than a day apart is not a clock, it is a bad message.
    if (Math.abs(d) > 86_400_000) return;
    this.samples.push(d);
    if (this.samples.length > KEEP) this.samples.shift();
  }

  /** Milliseconds to add to the local clock to read the host's. 0 until a sample arrives. */
  get offset(): number {
    return this.samples.length ? Math.max(...this.samples) : 0;
  }

  now(localNow = Date.now()): number {
    return localNow + this.offset;
  }

  reset() {
    this.samples = [];
  }
}
