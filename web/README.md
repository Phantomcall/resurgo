# Control room

Shows what Resurgo is doing, as a scene and in words. It only reads: nothing here can change the cluster.

| In the scene | It means |
|---|---|
| A tower | A server (virtax calls it a worker) |
| A block of lit floors | A machine. The windows are its memory, running. |
| Its reflection in the pool | Its newest snapshot, in virtax's shared pool |
| Lit floors that don't match their reflection | A machine that restarted and lost its memory. The reflection is its last good snapshot. |
| Grey floors with no reflection | A machine that isn't protected |
| A dark tower with a red light | A dead server. Faint light in the windows means its power isn't confirmed off. |
| Rain that stops in mid-air | A machine is down |
| Fog | No contact with Resurgo, so the picture may be out of date |

Every state is also written beside the tower, with its own mark, so nothing depends on colour.

## Run it

You need Node 24.

```bash
npm install
ssh -L 7600:127.0.0.1:7600 SERVER  # in another terminal: SERVER is the computer that runs Resurgo
npm run dev                        # http://localhost:7610
```

The recorded power cut needs nothing else: open http://localhost:7610/#/recording. It is a real one, from [Lifeline's tests](../results/manual-2026-12-26-lifeline/README.md).

For the live pages without a cluster, use the sample status API instead of the tunnel:

```bash
npm run api            # a power cut every 40 seconds, with the times of a real one
npm run api -- stuck   # also: two, broken, back, restart, hand, stopped, calm, empty, many
```

`npm run build` writes `dist/`. Any web server can host it. The Evidence page and the recorded power cut work with no cluster at all. For the live pages, that server must also pass `/v1` on to the status API.

`npm test` checks the connection, the words and the scene's logic.

## Where things are

| File | Job |
|---|---|
| `src/live/` | Reads the status API and `evidence.json`, and checks every answer |
| `src/words.ts` | Every headline and label, worked out from those answers |
| `src/replay.ts` | Plays a finished recovery again, slowed down |
| `src/scene/director.ts` | Decides what the scene shows, and how it moves there |
| `src/scene/scene.ts`, `shaders.ts` | Draw it |
| `src/pages/` | Overview, Recoveries, Replay and Evidence |

The Evidence page reads `public/evidence.json`, which `cargo run -p resurgo-report` writes. To work on its design before there are runs, open `/?sample#/evidence` on the development server. Those runs are made up, and the page says so.
