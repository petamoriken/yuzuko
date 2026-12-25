onmessage = async (event) => {
  postMessage([event.data.name, await event.data.text()]);
};
