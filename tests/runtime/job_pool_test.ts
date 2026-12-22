// A job that waits for another job must not stop it from running.

async function scratch(): Promise<string> {
  const path = await Yuzuko.makeTempFile();
  await Yuzuko.writeTextFile(path, "lock");
  return path;
}

Yuzuko.test("other methods run while lock waits", async () => {
  const path = await scratch();
  using holder = await Yuzuko.open(path, { read: true, write: true });
  using waiter = await Yuzuko.open(path, { read: true, write: true });
  holder.lockSync(true);
  const locked = waiter.lock(true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  waiter.isTerminal();
  holder.unlockSync();
  await locked;
  waiter.unlockSync();
  await Yuzuko.remove(path);
});

Yuzuko.test("many waiting locks do not stop unlock", async () => {
  const path = await scratch();
  using holder = await Yuzuko.open(path, { read: true, write: true });
  await holder.lock(true);
  const waiters = [];
  for (let index = 0; index < 16; index++) {
    const file = await Yuzuko.open(path, { read: true, write: true });
    waiters.push(file.lock(true).then(() => file.close()));
  }
  await Yuzuko.stat(path);
  await holder.unlock();
  await Promise.all(waiters);
  await Yuzuko.remove(path);
});
