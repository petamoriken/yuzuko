const omitted = new Yuzuko.Window();
const explicit = new Yuzuko.Window({ width: 10, height: 11 });
console.log(`${omitted.innerWidth}x${omitted.innerHeight}`);
console.log(`${explicit.innerWidth}x${explicit.innerHeight}`);
omitted.close();
explicit.close();
