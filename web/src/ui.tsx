/**
 * The one thing the design artifact's template had that JSX does not.
 *
 * `style-hover="background:#221F1B"` sat next to an inline `style`, and an
 * inline style cannot be overridden by a class without `!important`. Merging the
 * hover declaration into the same style object keeps every hover state exactly
 * as authored, with no stylesheet and no specificity fight.
 */

import {
  useState,
  type CSSProperties,
  type DragEvent,
  type MouseEvent,
  type ReactNode,
} from 'react';

export function Hov(props: {
  style: CSSProperties;
  hover: CSSProperties;
  onClick?: (e: MouseEvent) => void;
  onMouseDown?: (e: MouseEvent) => void;
  // The photo picker is a drop target as well as a button, and it wants the
  // same hover it already had.
  onDrop?: (e: DragEvent) => void;
  onDragOver?: (e: DragEvent) => void;
  onDragLeave?: (e: DragEvent) => void;
  children?: ReactNode;
}) {
  const { style, hover, children, onClick, onMouseDown, onDrop, onDragOver, onDragLeave } = props;
  const [on, setOn] = useState(false);
  return (
    <div
      onClick={onClick}
      onMouseDown={onMouseDown}
      onDrop={onDrop}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      style={on ? { ...style, ...hover } : style}
      onMouseEnter={() => setOn(true)}
      onMouseLeave={() => setOn(false)}
    >
      {children}
    </div>
  );
}
