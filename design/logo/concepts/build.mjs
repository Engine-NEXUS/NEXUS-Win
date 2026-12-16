import fs from "node:fs";
const meta = [
  ["A", "Split N", "a-split-n.svg", "The N cut down a vertical mirror. Left half is the dark theme with a light N; right half is the light theme with a dark N. The letter stays whole while the world flips around it."],
  ["B", "Horizon", "b-horizon.svg", "Grown out of today's icon (two stacked pills in a blue disc). The horizon is the mirror: a dark pill in the light world above, its light reflection in the dark world below, like a shape over still water."],
  ["C", "Twin halves", "c-twin-halves.svg", "The companion orb split open into two facing halves, each with one eye in the other's colour. The blue bar between them is the mirror itself. No letter, so it works as a pure symbol."],
  ["D", "Point mirror", "d-point-mirror.svg", "A rounded app tile cut corner to corner, with the N inverted on each side. Turn it upside down and it is the same mark, so dark and light are exact reflections through the centre."],
];
const concepts = meta.map(([key, name, file, idea]) => ({ key, name, idea, svg: fs.readFileSync(file, "utf8") }));
const out = fs.readFileSync("page.template.html", "utf8").replace("/*CONCEPTS*/", JSON.stringify(concepts));
fs.writeFileSync("index.html", out.replace(/\r\n/g, "\n"));
console.log("ok", out.length);
