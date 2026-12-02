function touchAuditTarget(): void {
  const target = Yuzuko.args[0];
  if (target === undefined) {
    throw new Error("missing path");
  }
  try {
    Yuzuko.readTextFileSync(target);
    console.error("allowed-audit");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (message.includes("Requires read")) {
      console.error("denied-audit");
    } else {
      console.error("allowed-audit");
    }
  }
}

touchAuditTarget();
console.error("ignore-console-line");
