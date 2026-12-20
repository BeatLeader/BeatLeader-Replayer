// a picked folder's files are named by their path in it
export const readPickedFiles = (files: Iterable<File>) =>
  Promise.all(
    Array.from(files, async (file) => ({
      name: file.webkitRelativePath || file.name,
      bytes: new Uint8Array(await file.arrayBuffer()),
    })),
  );
