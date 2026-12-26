import { Container, Graphics, Text } from "./pixi.js";

export function prepare(width: number, height: number): Container {
  const stage = new Container();
  stage.addChild(new Graphics().rect(0, 0, width, height).fill("#141820"));

  const text = new Text({
    text: "Hello, Yuzuko!",
    anchor: 0.5,
    style: { fill: "#f4f0e6", fontFamily: "sans-serif", fontSize: 64 },
  });
  text.position.set(width / 2, height / 2);
  stage.addChild(text);
  return stage;
}
