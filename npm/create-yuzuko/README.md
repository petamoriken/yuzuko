# create-yuzuko

Create a [Yuzuko](https://github.com/petamoriken/yuzuko) project.

```sh
npm create yuzuko
```

`npm create` is an alias of `npm init`. `npm init yuzuko` runs this package. The command writes `package.json`, `tsconfig.json`, `main.ts`, `main_test.ts`, and `src/window.ts` into the current directory. `src/window.ts` opens a window. `main.ts` prepares its 2d context and draws one frame with `requestAnimationFrame`. A directory argument creates that directory:

```sh
npm create yuzuko my-app
```

`package.json` depends on `@yuzuko/cli`, `@yuzuko/types`, and TypeScript 7.1.2. `npm install` installs them. `npm start` runs `main.ts`. `npm run dev` runs `main.ts` with `--watch-hmr`. Saving `main.ts` redraws and leaves the window in place. `npm test` runs `main_test.ts`. `npm run check` typechecks the project.

An existing project file, or a `src` path that is not a directory, is left in place.

`create-yuzuko` requires Node.js 22 or newer.
