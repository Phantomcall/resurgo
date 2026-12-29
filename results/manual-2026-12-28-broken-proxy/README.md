# A strict proxy that is broken on purpose, 28 December 2026

In strict mode, no confirmed write may ever be lost (promise 5). A test that always passes proves nothing. So we broke the strict proxy on purpose, and made a run with it on `quorum-lab`, with virtax 0.1.23. All times are in UTC.

**This is not a result of Resurgo.** Its version is `f6cdac74c771-dirty`, because of the mistake that we put in.

**The mistake** is one word, in [`broken.diff`](broken.diff). A reply has to wait for a snapshot that began after the service gave it. The broken proxy also released the replies that came in while a snapshot was being taken, although that snapshot doesn't have their writes.

**Quorum found it.** Only promise 5 was broken, as it should be:

| Promise | Verdict |
|---|---|
| 1. Bounded loss | kept |
| 2. No holes | kept |
| 3. One copy | kept |
| 4. Automatic return | kept, after 18.9 s |
| 5. Strict mode | **broken: 12 of 1,721 confirmed writes were lost** |

17 writes were sent between the restored snapshot and the power cut. 13 of them were confirmed too early, before the cut. With the correct proxy, that was 0 in each of our 12 strict runs.

The run is in [`r-20261228-223401`](r-20261228-223401/summary.json). Two minutes before it, [the same test with the correct proxy](../r-20261228-223149/summary.json) kept all five promises.
