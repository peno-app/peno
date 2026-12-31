import { open, test } from "nsh/test";

test("an unpaired phone opens on pairing", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:chat-connect");
});
