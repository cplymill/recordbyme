import { type Dispatch, type SetStateAction, useRef, useState } from "react";
import { toast } from "sonner";
import type { AudioRegion } from "../types";
import { isMicrophone, isNarration, isSpeechSource } from "./narrationRegion";

export function useMicrophoneNoiseReduction(
	selected: AudioRegion | undefined,
	setRegions: Dispatch<SetStateAction<AudioRegion[]>>,
) {
	const [pending, setPending] = useState<AudioRegion>();
	const request = useRef(0);
	async function change(enabled: boolean) {
		if (!selected || !isSpeechSource(selected)) return;
		const token = ++request.current;
		setPending(undefined);
		if (enabled === Boolean(selected.unfilteredAudioPath)) return;
		try {
			if (enabled) setPending(selected);
			const audioPath = enabled
				? await window.electronAPI.reduceMicrophoneNoise(selected.audioPath)
				: selected.unfilteredAudioPath;
			if (!audioPath || request.current !== token) return;
			setRegions((regions) => {
				// Ignore a result if the clip was deleted, edited, or replaced while processing.
				if (!regions.includes(selected)) return regions;
				return regions.map((region) =>
					region === selected
						? {
								...region,
								isVoiceOver: isNarration(region),
								isMicrophone: isMicrophone(region),
								audioPath,
								unfilteredAudioPath: enabled ? region.audioPath : undefined,
							}
						: region,
				);
			});
		} catch (error) {
			if (request.current === token)
				toast.error(`Microphone noise reduction failed: ${String(error)}`);
		} finally {
			if (request.current === token) setPending(undefined);
		}
	}
	return {
		microphoneNoiseReduction:
			selected && isSpeechSource(selected)
				? Boolean(selected.unfilteredAudioPath)
				: undefined,
		reducingMicrophoneNoise: Boolean(pending && pending === selected),
		onMicrophoneNoiseReductionChange: change,
	};
}
