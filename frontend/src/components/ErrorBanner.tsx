export function ErrorBanner({ message }: { message: string }) {
  return (
    <div role="alert" className="rounded border border-red-200 bg-red-50 text-red-800 p-3 mb-4">
      {message}
    </div>
  );
}
