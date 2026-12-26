# Control room

Shows what Resurgo is doing, as a scene and in words. It only reads: nothing here can change the cluster.

| In the scene | It means |
|---|---|
| A tower | A server (virtax calls it a worker) |
| A block of lit floors | A machine. The windows are its memory, running. |
| Its reflection in the pool | Its newest snapshot, in virtax's shared pool |
| Grey floors with no reflection | A machine that isn't protected |
| A dark tower with a red light | A dead server. Faint light in the windows means its power isn't confirmed off. |
| Rain that stops in mid-air | A machine is down |
| Fog | No contact with Resurgo, so the picture may be out of date |

Every state is also written beside the tower, with its own mark, so nothing depends on colour.

## Run it

You need Node 24.

```bash
npm install
ssh -L 7600:127.0.0.1:7600 ctl-0   # in another terminal: the status API only listens on ctl-0
npm run dev                        # http://localhost:7610
```

Without a cluster, use the sample status API instead of the tunnel:

```bash
npm run api            # a power cut every 40 seconds, with the times of a real one
npm run api -- stuck   # also: two, calm, empty, many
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
