// Заглушка device-sim по контракту lib/device-sim.mjs — только для теста стенда.
const args = process.argv.slice(2);
const opt = (k) => args[args.indexOf(k) + 1];
const cmd = args.find((a, i) => !a.startsWith("--") && !args[i - 1]?.startsWith("--"));
if (cmd === "login-dev") console.log(JSON.stringify({ session: "s-123", device_id: "d-sim" }));
else if (cmd === "status") console.log(JSON.stringify({ session: opt("--session") ?? null, name: opt("--name") }));
else if (cmd === "serve") {
  let n = 0;
  setInterval(() => console.log(JSON.stringify({ event: "command", id: ++n, state: "done" })), 50);
} else {
  console.error(`неизвестная команда ${cmd}`);
  process.exit(3);
}
