import fs from "node:fs";
const meta = [
  ["N1", "Ribbon", "round2/n1-ribbon.svg", "The N as one folded strip. The two upright faces show the light side, the diagonal shows the dark back of the same ribbon: one surface, two worlds, flipped where it folds. Sits on a blue tile, so it never vanishes on a white or black background."],
  ["N2", "Mirror stroke", "round2/n2-negative-diagonal.svg", "The diagonal of the N is the mirror itself. The disc splits along that blue stroke into a dark world and a light world, and each upright takes the other world's colour."],
  ["N3", "Monoline", "round2/n3-monoline.svg", "A soft, rounded single-line N, closer to the companion orb's friendly shapes. The line changes colour where it crosses the vertical mirror."],
  ["N4", "Rotor", "round2/n4-rotor.svg", "An N can't mirror left to right (it turns into И), but it is the same upside down. So the N is two identical halves, one light and one dark, turned 180° into each other with a thin gap at the centre. The Sonos wordmark uses the same rotation trick."],
];
const concepts = meta.map(([key, name, file, idea]) => ({ key, name, idea, svg: fs.readFileSync(file, "utf8") }));
let out = fs.readFileSync("page.template.html", "utf8").replace("/*CONCEPTS*/", JSON.stringify(concepts));
out = out.replace("NEXUS · logo concepts · round 1", "NEXUS · logo concepts · round 2 · Split N")
  .replace("Mirror world: four marks", "Split N: four new letterforms")
  .replace(/<p>Each mark is the dark theme[\s\S]*?<\/p>/, `<p>You picked Split N. These four keep its idea, the dark and light themes reflecting each other, and redraw the N itself in four different constructions: a folded ribbon, a negative-space diagonal, a rounded monoline and a two-piece rotor. Each is shown on white and near-black, at 128 px, and at real 32 and 16 px (magnified) so you can judge the tray icon. Round 1 is kept in the folder as round1.html.</p>`)
  .replace("<span>Concept ${c.key}</span>", "<span>${c.key}</span>");
fs.writeFileSync("index.html", out.replace(/\r\n/g, "\n"));
console.log("ok");
