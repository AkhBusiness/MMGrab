// Leaves out a 25 MB file that only WebGPU (3D graphics) needs. MMGrab does not use it.
const { rmSync } = require('node:fs')
const { join } = require('node:path')
exports.default = async ({ appOutDir }) => rmSync(join(appOutDir, 'dxcompiler.dll'), { force: true })
