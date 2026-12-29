import { useEffect, useRef } from 'react';
import { createOrb } from '../orbCanvas.js';

export default function Orb({ state = 'idle' }) {
  const canvasRef = useRef(null);
  const orbRef = useRef(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const orb = createOrb(canvas);
    orbRef.current = orb;
    return () => {
      orbRef.current = null;
      orb.destroy();
    };
  }, []);

  useEffect(() => {
    orbRef.current?.setState(state);
  }, [state]);

  return <canvas ref={canvasRef} className="orb-canvas" aria-hidden="true" />;
}
