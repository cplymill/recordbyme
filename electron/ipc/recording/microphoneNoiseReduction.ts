import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);
// At 48 kHz afftdn delays the signal by 1,200 samples. Flush the tail and
// remove the leading delay so trimmed clips keep their original sync points.
const filters = [
	"aresample=48000",
	"highpass=f=90",
	"apad=pad_len=1200",
	"afftdn=nr=16:nf=-38:tn=1:gs=5",
	"atrim=start_sample=1200",
	"asetpts=PTS-STARTPTS",
].join(",");

export async function reduceMicrophoneNoise(input: string, directory: string, ffmpeg: string) {
	const { size, mtimeMs } = await fs.stat(input);
	const key = createHash("sha256")
		.update(JSON.stringify([input, size, mtimeMs, filters]))
		.digest("hex");
	const output = path.join(directory, `Noise-reduced-${key}.wav`);
	if (
		await fs.stat(output).then(
			(stat) => stat.isFile(),
			() => false,
		)
	)
		return output;

	await fs.mkdir(directory, { recursive: true });
	const temporary = path.join(directory, `Noise-reduction-${randomUUID()}.wav`);
	try {
		await run(
			ffmpeg,
			[
				"-nostdin",
				"-loglevel",
				"error",
				"-protocol_whitelist",
				"file",
				"-i",
				input,
				"-map",
				"0:a:0",
				"-af",
				filters,
				"-c:a",
				"pcm_s24le",
				"-rf64",
				"auto",
				temporary,
			],
			{ windowsHide: true },
		);
		await fs.rename(temporary, output);
		return output;
	} finally {
		await fs.rm(temporary, { force: true }).catch(() => undefined);
	}
}
