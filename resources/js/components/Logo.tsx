export function Logo({ className = 'size-8' }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            className={`inline-block shrink-0 ${className}`}
            viewBox="276 256 701 701"
            fill="none"
            stroke="currentColor"
            strokeLinecap="round"
            xmlns="http://www.w3.org/2000/svg"
        >
            <path d="M449.5 418.9A264.5 264.5 0 1 0 803.5 418.9" strokeWidth="88" />
            <path d="M627 336V592" strokeWidth="96" />
        </svg>
    );
}
