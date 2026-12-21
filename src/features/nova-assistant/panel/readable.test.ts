import { describe, expect, it } from "vitest";
import { readable } from "./readable";

/** What each link says and where it leads. */
const linksOf = (markdown: string, streaming = false) => {
  const { text, links } = readable(markdown, streaming);
  return links.map((link) => [text.slice(link.start, link.end), link.url]);
};

describe("NOVA's reply as the island shows it", () => {
  it("drops the formatting and keeps the words and the lines", () => {
    expect(readable("# Wetter\n\n- **Heute:** 12 °C\n- Morgen: `14 °C`").text).toBe("Wetter\n• Heute: 12 °C\n• Morgen: 14 °C");
    expect(readable("Datei_name_v2.txt *wichtig*").text).toBe("Datei_name_v2.txt wichtig");
    expect(readable("Erstens.\n\n---\n\n> Zweitens,\n~~nie~~").text).toBe("Erstens.\nZweitens,\nnie");
    expect(readable("| A | B |\n|---|:--:|\n| 1 | 2 |").text).toBe("| A | B |\n| 1 | 2 |");
  });

  it("keeps code as it is, also one that is still coming in", () => {
    expect(readable("So geht es:\n```python\n# Start\nprint(__name__)\n```\nFertig.").text).toBe("So geht es:\n# Start\nprint(__name__)\nFertig.");
    expect(readable("Los:\n```sh\nnpm run *.js").text).toBe("Los:\nnpm run *.js");
    expect(readable("Nimm `a*b*c`.").text).toBe("Nimm a*b*c.");
  });

  it("knows where the addresses are and where they lead", () => {
    expect(linksOf("Schau [bei Wikipedia](https://de.wikipedia.org/wiki/Berlin_(Stadt)) nach, **[hier](http://a.de)**.")).toEqual([
      ["bei Wikipedia", "https://de.wikipedia.org/wiki/Berlin_(Stadt)"],
      ["hier", "http://a.de/"],
    ]);
    expect(linksOf("Siehe https://nova.example/hilfe, (auch <https://b.de/x>).")).toEqual([
      ["nova.example/hilfe", "https://nova.example/hilfe"],
      ["b.de/x", "https://b.de/x"],
    ]);
    const { text } = readable("(siehe https://a.de/b).");
    expect(text).toBe("(siehe a.de/b).");
  });

  it("links nothing but plain web addresses", () => {
    expect(linksOf("[x](javascript:alert(1)) [y](file:///C:/x.txt) [z](https://bank.de@boese.example/) [w](nova://x)")).toEqual([]);
    expect(readable("[x](javascript:alert(1))").text).toBe("x");
  });

  it("never lets an address say one thing and lead to another", () => {
    expect(linksOf("[https://bank.de/login](https://boese.example/x) und [bank.de](https://boese.example)")).toEqual([
      ["boese.example/x", "https://boese.example/x"],
      ["boese.example", "https://boese.example/"],
    ]);
    // Letters that only look like others are written out.
    expect(linksOf("[https://xn--pple-43d.com](https://аpple.com/)")[0]![0]).toBe("xn--pple-43d.com");
  });

  it("waits with an address that isn't whole yet", () => {
    expect(linksOf("Auf https://de.wiki", true)).toEqual([]);
    expect(linksOf("Auf https://de.wikipedia.org und", true)).toHaveLength(1);
    expect(linksOf("Auf https://de.wikipedia.org")).toHaveLength(1);
  });
});
