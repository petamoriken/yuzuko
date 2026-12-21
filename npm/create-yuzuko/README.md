# create-yuzuko

Create a [Yuzuko](https://github.com/petamoriken/yuzuko) project.

```sh
npm create yuzuko
```

`npm create` is an alias of `npm init`. `npm init yuzuko` runs this package. When the terminal can ask, the command asks for a project name and a template. The project name defaults to `yuzuko-app`. `.` is the current directory. Arrow keys move through the templates and Enter accepts one.

```sh
npm create yuzuko my-app -- --template webgl
```

`--template` is `canvas-2d`, `webgl`, or `webgpu`. Without a question, a missing directory is the current directory and a missing template is Canvas 2D.

The command writes `package.json`, `tsconfig.json`, `main.ts`, `main_test.ts`, and `src/window.ts`. The WebGL and WebGPU templates also write shader source and `src/triangle.ts`. `src/window.ts` opens a window. `main.ts` draws one frame with `requestAnimationFrame`. Canvas 2D prepares a 2d context and draws `Hello, Yuzuko!`. WebGL and WebGPU load the shader with `{ type: "text" }`, prepare the draw before that frame, and the frame clears the surface and draws a white triangle.

`package.json` depends on `@yuzuko/cli`, `@yuzuko/types`, and TypeScript 7.1.2. `npm install` installs them. `npm start` runs `main.ts`. `npm run dev` runs `main.ts` with `--watch-hmr`. Saving `main.ts` redraws and leaves the window in place. `npm test` runs `main_test.ts`. `npm run check` typechecks the project.

An existing project file, or a `src` path that is not a directory, is left in place.

`create-yuzuko` requires Node.js 22 or newer.
