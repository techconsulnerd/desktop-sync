<script lang="ts">
	import { AlertDialog as AlertDialogPrimitive } from "bits-ui";
	import { buttonVariants } from "../button/index.js";
	import { cn } from "$lib.js";

	let {
		ref = $bindable(null),
		class: className,
		variant,
		size,
		...restProps
	}: AlertDialogPrimitive.ActionProps & {
		variant?: "default" | "destructive" | "outline" | "secondary" | "ghost" | "link";
		size?: "default" | "sm" | "lg" | "icon" | "icon-sm" | "icon-lg";
	} = $props();
</script>

<AlertDialogPrimitive.Action
	bind:ref
	data-slot="alert-dialog-action"
	class={cn(buttonVariants({ variant, size }), className)}
	{...restProps}
/>
