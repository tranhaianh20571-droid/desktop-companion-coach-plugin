/** 很淡的海底氛围：少量不规则气泡 + 低透明幻影光团。 */
export function SeaAmbient() {
  return (
    <div className="sea-ambient" aria-hidden="true">
      <span className="sea-ambient__ghost sea-ambient__ghost--a" />
      <span className="sea-ambient__ghost sea-ambient__ghost--b" />
      {[1, 2, 3, 4, 5, 6].map((index) => (
        <span key={index} className={`sea-ambient__bubble sea-ambient__bubble--${index}`} />
      ))}
      {[1, 2, 3].map((index) => (
        <span key={`still-${index}`} className={`sea-ambient__bubble sea-ambient__bubble--still${index}`} />
      ))}
    </div>
  )
}
