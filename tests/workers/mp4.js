self.postMessage({
  demux: typeof Yuzuko.demux === "function",
  Demuxer: typeof Yuzuko.Demuxer === "function",
  globalDemuxer: globalThis.Demuxer === undefined,
});
