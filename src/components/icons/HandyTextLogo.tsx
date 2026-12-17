const HandyTextLogo = ({
  width,
  height,
  className,
}: {
  width?: number;
  height?: number;
  className?: string;
}) => {
  return (
    <svg
      width={width}
      height={height}
      className={className}
      viewBox="0 0 930 328"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label="Orate"
    >
      <text
        x="465"
        y="252"
        textAnchor="middle"
        fontFamily="'Instrument Serif', Georgia, 'Times New Roman', serif"
        fontSize="288"
        fontStyle="italic"
        className="logo-primary"
      >
        Orate
      </text>
    </svg>
  );
};

export default HandyTextLogo;
