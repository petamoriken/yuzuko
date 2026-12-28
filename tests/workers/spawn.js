self.onmessage = async (event) => {
  try {
    const output = await new Yuzuko.Command(event.data.command, {
      args: event.data.args,
    }).output();
    postMessage({
      code: output.code,
      stdout: new TextDecoder().decode(output.stdout),
    });
  } catch (error) {
    postMessage({
      error: error instanceof Error ? error.message : String(error),
    });
  }
};
postMessage({ ready: true });
