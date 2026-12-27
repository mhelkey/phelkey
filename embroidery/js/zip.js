// Packs files into an uncompressed zip.

const CRC_TABLE = Uint32Array.from({ length: 256 }, (_, i) => {
  let value = i;
  for (let bit = 0; bit < 8; bit++) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
  return value;
});

function checksum(bytes) {
  let value = ~0;
  for (const byte of bytes) value = CRC_TABLE[(value ^ byte) & 255] ^ (value >>> 8);
  return ~value >>> 0;
}

/** Build a header from [size in bytes, value] pairs, lowest byte first. */
function header(...fields) {
  const bytes = [];
  for (const [size, value] of fields) {
    for (let i = 0; i < size; i++) bytes.push((value >>> (8 * i)) & 255);
  }
  return Uint8Array.from(bytes);
}

/** `files` is a list of { name, data }, where data is a Uint8Array. Returns a Blob. */
export function zip(files) {
  const now = new Date();
  const time = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
  const date = ((now.getFullYear() - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
  const VERSION = 20;
  const contents = [];
  const directory = [];
  let offset = 0;
  let directorySize = 0;

  for (const { name, data } of files) {
    const nameBytes = new TextEncoder().encode(name);
    const shared = [
      [2, VERSION], [2, 0], [2, 0], [2, time], [2, date],
      [4, checksum(data)], [4, data.length], [4, data.length], [2, nameBytes.length], [2, 0],
    ];
    const local = header([4, 0x04034b50], ...shared);
    const entry = header(
      [4, 0x02014b50], [2, VERSION], ...shared,
      [2, 0], [2, 0], [2, 0], [4, 0], [4, offset],
    );
    contents.push(local, nameBytes, data);
    directory.push(entry, nameBytes);
    offset += local.length + nameBytes.length + data.length;
    directorySize += entry.length + nameBytes.length;
  }
  const end = header(
    [4, 0x06054b50], [2, 0], [2, 0], [2, files.length], [2, files.length],
    [4, directorySize], [4, offset], [2, 0],
  );
  return new Blob([...contents, ...directory, end]);
}
