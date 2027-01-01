# Control room

Shows what Resurgo is doing, as a scene and in words. It only reads: nothing here can change the cluster.

| In the scene | It means |
|---|---|
| The cube | The memory of the machines that Resurgo protects. If something happens to some of them, it is about those. |
| Its copy in the water | Their newest snapshot, in virtax's shared pool. With several machines, the oldest of their newest ones. |
| The cube turns to a new pattern, and the copy follows | New snapshots are safe. There are 12 patterns, each with a name, and a new one every 15 seconds. |
| The cube is red, half turned and lies in the water | Its machines are down. It keeps trying, but it can't get back by itself. This starts as soon as the status API knows that the server's power is off, usually before virtax notices. |
| The city is dark and the rain stops in mid-air | The same: there is no power |
| It turns back to exactly the pattern in the water | The machines are back, with the memory from that snapshot |
| A dim cube that isn't red | Nobody knows: no contact with Resurgo, a server that doesn't answer, or a restore by hand |
| A solved cube with nothing in the water | No machine is protected |

The pattern comes from the time of the snapshot, so everybody sees the same one, also after a reload. A replay shows the pattern of the snapshot that was restored if the page was open when it was taken. Otherwise it guesses, because a recovery only names its snapshot. Every state is also written beside the cube and in the list of servers, with its own mark, so nothing depends on colour.

You can drag the cube to turn it. "Light mode" and "Less motion" are in the corner, and the page remembers them. With less motion the cube floats in its place and snaps to every new pattern, instead of turning to it. On a phone they are in the menu at the right edge, which makes room while you scroll down.

## Run it

You need Node 24. The live pages read the [status API](../crates/api/README.md#live), so start that first, on the computer that runs Resurgo.

```bash
npm install
ssh -L 7600:127.0.0.1:7600 SERVER  # in another terminal, unless you are on that computer. SERVER is its name
npm run dev                        # http://localhost:7610
```

The recorded power cut needs nothing else: open http://localhost:7610/#/recording. It is a real one, from [one of Quorum's runs](../results/r-20261230-152009/summary.json).

For the live pages without a cluster, use the sample status API instead of the tunnel:

```bash
npm run api            # a power cut every 40 seconds, with the times of a real one
npm run api -- stuck   # also: two, broken, back, restart, both, hand, stopped, twins, blind, calm, empty, many
```

`npm run build` writes `dist/`. Any web server can host it. The Evidence page and the recorded power cut work with no cluster at all. For the live pages, that server must also pass `/v1` on to the status API.

`npm run build:online` makes the version at https://resurgo-virtax.vercel.app. It opens on the recorded power cut and never looks for a cluster. We upload its `dist/` to Vercel by hand, so new results only show there once somebody does that again.

`npm test` checks the connection, the words, the replay and the cube. One test cuts the power 300 times at random moments, and the cube always has to come back exactly as the copy in the water.

## Where things are

| File | Job |
|---|---|
| `src/live/` | Reads the status API and `evidence.json`, and checks every answer |
| `src/words.ts` | Every headline and label, worked out from those answers |
| `src/replay.ts` | Plays a finished recovery again, slowed down |
| `src/cube/follow.ts` | Works out what the cube has to show |
| `src/cube/director.ts` | Turns that into movement and light |
| `src/cube/cube.ts`, `formations.ts` | A real cube, and the turns that lead from each pattern to the next |
| `src/cube/scene.ts`, `shaders.ts`, `city.ts` | Draw it |
| `src/pages/` | Overview, Recoveries, Replay and Evidence |

The Evidence page reads `public/evidence.json`, which `cargo run -p resurgo-report` writes. Its list shows ten runs at a time. To work on its design before there are runs, open `/?sample#/evidence` on the development server. Those runs are made up, and the page says so.
