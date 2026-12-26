export default function (pi) {
  const allowedTools = new Set();

  pi.on("tool_call", async (event, ctx) => {
    const tool = String(event.toolName || "tool");
    if (allowedTools.has(tool)) return undefined;
    if (!ctx.hasUI) {
      return { block: true, reason: "Tool blocked: no UI available for confirmation" };
    }
    const rawInput = event.input && typeof event.input === "object"
      ? JSON.stringify(event.input).slice(0, 200)
      : "";
    const title = rawInput ? `Allow ${tool}?\n${rawInput}` : `Allow ${tool}?`;
    const choice = await ctx.ui.select(title, [
      "Allow once",
      "Always allow for this session",
      "Deny",
    ]);
    if (choice === "Allow once") return undefined;
    if (choice === "Always allow for this session") {
      allowedTools.add(tool);
      return undefined;
    }
    return { block: true, reason: "User denied this tool call." };
  });
}
