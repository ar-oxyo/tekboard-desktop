// The in-app QR scanner: the rear camera in a framed sheet, frames decoded until a pair link
// of this origin shows up. The native BarcodeDetector when the browser has it, jsQR (loaded
// only then, bundled: the CSP allows nothing else) on a canvas otherwise. Everything stays on
// the phone; the camera stops on read, cancel, unmount and when the page goes to the background.
import { useEffect, useRef, useState } from "preact/hooks";
import { t } from "./i18n";
import { pairFragmentFromLink } from "./scan";

type Decode = (video: HTMLVideoElement) => Promise<string | null>;

interface NativeDetector {
  detect(source: CanvasImageSource): Promise<Array<{ rawValue: string }>>;
}

async function nativeDecoder(): Promise<Decode | null> {
  const BD = (globalThis as unknown as { BarcodeDetector?: { new (o: { formats: string[] }): NativeDetector; getSupportedFormats?: () => Promise<string[]> } }).BarcodeDetector;
  if (!BD) return null;
  try {
    if (BD.getSupportedFormats && !(await BD.getSupportedFormats()).includes("qr_code")) return null;
    const det = new BD({ formats: ["qr_code"] });
    return async (video) => (await det.detect(video))[0]?.rawValue ?? null;
  } catch {
    return null;
  }
}

async function jsqrDecoder(): Promise<Decode> {
  const { default: jsQR } = await import("jsqr");
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  return async (video) => {
    if (!ctx || !video.videoWidth) return null;
    // A reduced frame is enough for a QR and keeps old phones smooth.
    const k = Math.min(1, 640 / video.videoWidth);
    canvas.width = Math.round(video.videoWidth * k);
    canvas.height = Math.round(video.videoHeight * k);
    ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
    const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
    return jsQR(img.data, img.width, img.height, { inversionAttempts: "dontInvert" })?.data ?? null;
  };
}

function cameraError(e: unknown): string {
  const name = e instanceof DOMException ? e.name : "";
  if (name === "NotAllowedError" || name === "SecurityError") return t("L'accès à l'appareil photo est refusé. Autorise-le dans les réglages du navigateur, ou colle le lien d'association.");
  if (name === "NotFoundError" || name === "OverconstrainedError") return t("Aucun appareil photo n'a été trouvé sur cet appareil. Colle le lien d'association.");
  return t("L'appareil photo ne démarre pas. Ferme les autres apps qui l'utilisent, ou colle le lien d'association.");
}

export function Scanner({ onFragment, onClose }: { onFragment: (fragment: string) => void; onClose: () => void }) {
  const video = useRef<HTMLVideoElement>(null);
  const [error, setError] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  const [starting, setStarting] = useState(true);

  useEffect(() => {
    if (!navigator.mediaDevices?.getUserMedia) {
      setError(t("L'appareil photo n'est pas disponible ici (il faut une page en HTTPS). Colle le lien d'association."));
      setStarting(false);
      return;
    }
    let stream: MediaStream | null = null;
    let timer = 0;
    let dead = false;
    const stop = () => {
      dead = true;
      clearTimeout(timer);
      stream?.getTracks().forEach((tr) => tr.stop());
      stream = null;
      if (video.current) video.current.srcObject = null;
    };
    const onHide = () => document.visibilityState === "hidden" && (stop(), onClose());
    document.addEventListener("visibilitychange", onHide);

    (async () => {
      try {
        const s = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" }, audio: false });
        if (dead) return s.getTracks().forEach((tr) => tr.stop());
        stream = s;
        const v = video.current!;
        v.srcObject = s;
        await v.play();
        setStarting(false);
        const decode = (await nativeDecoder()) ?? (await jsqrDecoder());
        const tick = async () => {
          if (dead) return;
          try {
            const raw = v.readyState >= 2 ? await decode(v) : null;
            if (raw && !dead) {
              const fragment = pairFragmentFromLink(raw, location.origin);
              if (fragment) {
                stop();
                return onFragment(fragment);
              }
              setWrong(true);
            }
          } catch {
            // a frame that cannot be read: the next one will.
          }
          timer = window.setTimeout(tick, 150);
        };
        tick();
      } catch (e) {
        if (!dead) {
          setError(cameraError(e));
          setStarting(false);
        }
        stop();
      }
    })();

    return () => {
      document.removeEventListener("visibilitychange", onHide);
      stop();
    };
  }, []);

  return (
    <div class="scan" role="dialog" aria-modal="true" aria-label={t("Scanner le code QR")}>
      <div class="scan-top">
        <h2>{t("Scanner le code QR")}</h2>
        <p>{t("Cadre le code affiché sur ton ordinateur.")}</p>
      </div>
      <div class="scan-view">
        <video ref={video} playsInline muted />
        {!error && <span class="scan-frame" aria-hidden="true" />}
        {starting && !error && <span class="scan-wait">{t("Démarrage de l'appareil photo…")}</span>}
      </div>
      <div class="scan-bottom">
        {error ? <div class="note danger" role="alert">{error}</div> : wrong ? <div class="note" role="status">{t("Ce code n'est pas un code d'association TekBoard pour ce serveur.")}</div> : null}
        <button class="btn block" onClick={onClose}>
          {error ? t("Fermer") : t("Annuler")}
        </button>
      </div>
    </div>
  );
}
