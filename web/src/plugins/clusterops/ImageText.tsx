const pinned = /(\S+@sha256:[0-9a-f]+)/;

export function shortImage(image: string) {
  const [named = image] = image.split('@');
  return named.split('/').at(-1) ?? named;
}

export function ImageText({ text }: { text: string }) {
  return (
    <>
      {text.split(pinned).map((part, index) =>
        index % 2 === 1 ? (
          <span key={`${part}-${String(index)}`} title={part} className="font-mono">
            {shortImage(part)}
          </span>
        ) : (
          part
        ),
      )}
    </>
  );
}
