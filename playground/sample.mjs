// The files the playground opens with.
export const SAMPLE = {
  'main.wts': `// WebAssembly TypeScript: the syntax of TypeScript, the machine of WebAssembly GC.
// Hover a name, type a dot, make a mistake; Run builds the module and calls main.
import { List } from 'std/list';
import './host.d';
import { print } from 'host';
import { fib } from './math';

class Greeter {
  readonly names: List<string> = new List<string>();
  add(name: string): void { this.names.push(name); }
  /** Greets each, and says how many there were. */
  greet(): i32 {
    for (const name of this.names) print(\`Hello, \${name}!\`);
    return this.names.length;
  }
}

export function main(): i32 {
  const g = new Greeter();
  g.add('world');
  g.add('Wasm GC');
  print(\`greeted \${g.greet()}\`);
  return fib(20);
}
`,
  'math.wts': `/** The n-th number of Fibonacci. */
export function fib(n: i32): i32 { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
`,
  'host.d.wts': `// What the page gives the module: print writes a line under Output.
declare module "host" {
  export function print(text: string): void;
}
`,
};
