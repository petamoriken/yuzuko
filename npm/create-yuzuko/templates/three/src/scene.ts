import {
  BoxGeometry,
  Color,
  DirectionalLight,
  HemisphereLight,
  Mesh,
  MeshStandardMaterial,
  PerspectiveCamera,
  Scene,
} from "three";

export interface World {
  scene: Scene;
  camera: PerspectiveCamera;
}

export function prepare(aspect: number): World {
  const scene = new Scene();
  scene.background = new Color("#141820");

  const cube = new Mesh(
    new BoxGeometry(1, 1, 1),
    new MeshStandardMaterial({ color: "#f4f0e6" }),
  );
  cube.rotation.set(0.5, 0.7, 0);
  scene.add(cube);

  const sun = new DirectionalLight("#ffffff", 2);
  sun.position.set(1, 2, 3);
  scene.add(sun, new HemisphereLight("#ffffff", "#141820", 1));

  const camera = new PerspectiveCamera(50, aspect, 0.1, 100);
  camera.position.z = 3;
  return { scene, camera };
}
