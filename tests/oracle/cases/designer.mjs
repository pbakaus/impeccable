// impeccable designer's port-ownership check (REN-2916, captain-4): a draw or a keep reaches the agent only when
// every process listening on the origin's port runs inside the designer's repository.
const NORM = [['outside /\\S+', 'g', 'outside <WS>']];
export default [
  // Refused: the origin isn't this machine.
  { id: 'designer-refuse-remote', verb: 'designer', args: ['check-origin', 'https://example.com'] },
  // Refused: a remote name that merely starts like a loopback address (floor read, finding 3).
  { id: 'designer-refuse-lookalike', verb: 'designer', args: ['check-origin', 'http://127.attacker.example:3000'] },
  // Refused: nothing of this user's listens there.
  { id: 'designer-refuse-unserved', verb: 'designer', args: ['check-origin', 'http://localhost:1'] },
  // Accepted: the listener is the engine's own live-server, started in the workspace.
  {
    id: 'designer-accept-own-server', workspace: 'live-html', normalize: NORM,
    steps: [
      { verb: 'live-server', args: ['--port=18763'], daemon: true, readyFile: '.impeccable/live/server.json', readyTimeoutMs: 15000 },
      { verb: 'designer', args: ['check-origin', 'http://127.0.0.1:18763'] },
      { verb: 'live-server', args: ['stop'] },
    ],
  },
];
