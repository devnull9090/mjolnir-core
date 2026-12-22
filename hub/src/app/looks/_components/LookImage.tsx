import { Shirt } from "lucide-react";

/**
 * A look's picture, or a neutral panel for one that has none yet: the owner
 * did not send a render, or it has not been reviewed. Fixed 16:9, so a grid
 * never shifts as pictures arrive. `alt` is empty where the name is beside it.
 */
export function LookImage({
  src,
  alt = "",
  priority = false,
  className = "",
}: {
  src: string | null;
  alt?: string;
  priority?: boolean;
  className?: string;
}) {
  return (
    <div className={`relative aspect-video overflow-hidden bg-surface-raised ${className}`}>
      {src ? (
        // eslint-disable-next-line @next/next/no-img-element
        <img
          src={src}
          alt={alt}
          width={640}
          height={360}
          loading={priority ? "eager" : "lazy"}
          fetchPriority={priority ? "high" : undefined}
          decoding="async"
          className="absolute inset-0 h-full w-full object-cover transition-transform duration-500 group-hover:scale-[1.04] motion-reduce:transition-none motion-reduce:group-hover:scale-100"
        />
      ) : (
        <div
          aria-hidden
          className="absolute inset-0 flex items-center justify-center bg-[radial-gradient(ellipse_at_30%_20%,#d4a84322,transparent_60%),linear-gradient(135deg,#1a2332,#0d1117)]"
        >
          <Shirt className="h-14 w-14 text-white/10" />
        </div>
      )}
    </div>
  );
}
