import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Vektor Quant — Base Operator Control Plane",
  description: "Internal operator dashboard for Vektor DeFi atomic arbitrage infrastructure on Base.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body className="min-h-screen antialiased">{children}</body>
    </html>
  );
}
