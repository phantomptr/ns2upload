// The names under the heart of stars, and what moves in it. They only ever become text.
import { drawStarHeart } from './starHeart.js';

const { names, anonymous } = await (await fetch('supporters.json')).json();
const all = names.length + anonymous;
const still = matchMedia('(prefers-reduced-motion: reduce)');
const list = document.querySelector('.thanks-names'), host = document.querySelector('.star-heart'), pause = document.getElementById('pause');

let heart;
const draw = () => {
  heart?.end();
  heart = drawStarHeart(host, { names, anonymous, rest: `${all} people`, still: still.matches });
  pause.hidden = still.matches;
  pause.textContent = 'Pause';
};
list.append(...names.map((name, i) => {
  const li = Object.assign(document.createElement('li'), { dir: 'auto', textContent: name });
  li.onpointerenter = () => heart.light(i);
  li.onpointerleave = () => heart.light(null);
  return li;
}));
const more = document.getElementById('more');
more.hidden = !anonymous;
more.textContent = `And ${anonymous} who gave without a name. Thank you too.`;
// Whoever wants to read in peace can stop the names in the middle.
pause.onclick = () => {
  const stop = pause.textContent === 'Pause';
  heart.pause(stop);
  pause.textContent = stop ? 'Go on' : 'Pause';
};
still.addEventListener('change', draw);
draw();
